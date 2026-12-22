//! Statistics over a time interval, and rankings.
//!
//! Interval statistics leave out plays of blacklisted artists. Ranks count them.

use std::collections::HashMap;

use chrono::NaiveDateTime;
use shared::{
    catalog::{Artist, TrackWithAlbum},
    play::Play,
    stats::{
        AverageReleaseYear, BestOfHour, Counted, Featurings, HourCount, Interval, Item, ItemKind,
        PerPeriod, Period, Rank, RankedItem, Ranking, Session, SessionPlay, SongCount,
        TimeListened, TimeSplit, TopItem,
    },
    user::{Metric, User},
};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use super::catalog;

const ITEMS_PER_HOUR: i64 = 20;
const SESSION_BREAK_MS: f64 = 10.0 * 60.0 * 1000.0;
const LONGEST_SESSIONS: i64 = 5;

/// Whose plays to look at, and the settings that change the numbers.
#[derive(Debug, Clone, Copy)]
pub struct Listener<'a> {
    pub user_id: Uuid,
    pub timezone: &'a str,
    pub metric: Metric,
    /// Length of the rankings per period.
    pub nb_elements: i64,
}

impl<'a> Listener<'a> {
    pub fn new(user: &'a User, server_timezone: &'a str) -> Self {
        Self {
            user_id: user.id,
            timezone: user.settings.timezone.as_deref().unwrap_or(server_timezone),
            metric: user.settings.metric_used,
            nb_elements: user.settings.nb_elements.into(),
        }
    }
}

fn per_period<T>(split: TimeSplit, start: Option<NaiveDateTime>, value: T) -> PerPeriod<T> {
    PerPeriod {
        period: start.and_then(|start| Period::new(split, start)),
        value,
    }
}

struct RankingRow {
    bucket: Option<NaiveDateTime>,
    item_id: String,
    count: i64,
}

/// The most played items of each period. `limit` applies to each period.
async fn ranking_rows(
    db: impl PgExecutor<'_>,
    listener: Listener<'_>,
    interval: Interval,
    split: TimeSplit,
    kind: ItemKind,
    metric: Metric,
    limit: Option<i64>,
) -> sqlx::Result<Vec<RankingRow>> {
    sqlx::query_as!(
        RankingRow,
        r#"WITH bucketed AS (
             SELECT time_bucket(played_at, $4, $5) AS bucket,
                    CASE $6 WHEN 'track' THEN track_id WHEN 'album' THEN album_id
                            ELSE primary_artist_id END AS item_id,
                    CASE $7 WHEN 'duration' THEN duration_ms ELSE 1 END AS weight
             FROM plays
             WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3
         ), counted AS (
             SELECT bucket, item_id, sum(weight) AS count FROM bucketed
             WHERE item_id IS NOT NULL GROUP BY bucket, item_id
         ), ranked AS (
             SELECT *, row_number() OVER (PARTITION BY bucket ORDER BY count DESC, item_id) AS place
             FROM counted
         )
         SELECT bucket, item_id AS "item_id!", count AS "count!" FROM ranked
         WHERE $8::bigint IS NULL OR place <= $8
         ORDER BY bucket, place"#,
        listener.user_id,
        interval.start,
        interval.end,
        listener.timezone,
        split.as_str(),
        kind.as_str(),
        metric.as_str(),
        limit,
    )
    .fetch_all(db)
    .await
}

/// Groups rows, which are sorted by period, and replaces ids by items. Drops
/// ids that are not stored yet, and periods left without any item.
fn group_ranking<T: Clone>(
    split: TimeSplit,
    rows: Vec<RankingRow>,
    items: &HashMap<String, T>,
) -> Vec<PerPeriod<Ranking<T>>> {
    let mut periods: Vec<PerPeriod<Ranking<T>>> = Vec::new();
    let mut current = None;
    for row in rows {
        let Some(item) = items.get(&row.item_id) else {
            continue;
        };
        if current != Some(row.bucket) {
            current = Some(row.bucket);
            periods.push(per_period(split, row.bucket, Ranking { items: Vec::new() }));
        }
        if let Some(period) = periods.last_mut() {
            period.value.items.push(Counted {
                item: item.clone(),
                count: row.count,
            });
        }
    }
    periods
}

fn item_ids(rows: &[RankingRow]) -> Vec<String> {
    rows.iter().map(|row| row.item_id.clone()).collect()
}

/// Always ranked by number of plays, whatever the user's metric.
pub async fn most_listened_songs(
    db: &PgPool,
    listener: Listener<'_>,
    interval: Interval,
    split: TimeSplit,
) -> sqlx::Result<Vec<PerPeriod<Ranking<TrackWithAlbum>>>> {
    let limit = Some(listener.nb_elements);
    let rows = ranking_rows(
        db,
        listener,
        interval,
        split,
        ItemKind::Track,
        Metric::Number,
        limit,
    )
    .await?;
    let tracks = tracks_with_album(db, &item_ids(&rows)).await?;
    Ok(group_ranking(split, rows, &tracks))
}

/// Ranked by the user's metric.
pub async fn most_listened_artists(
    db: &PgPool,
    listener: Listener<'_>,
    interval: Interval,
    split: TimeSplit,
) -> sqlx::Result<Vec<PerPeriod<Ranking<Artist>>>> {
    let limit = Some(listener.nb_elements);
    let rows = ranking_rows(
        db,
        listener,
        interval,
        split,
        ItemKind::Artist,
        listener.metric,
        limit,
    )
    .await?;
    let artists = catalog::artists(db, &item_ids(&rows)).await?;
    Ok(group_ranking(split, rows, &artists))
}

/// Every artist of each period, ranked by number of plays.
pub async fn different_artists(
    db: &PgPool,
    listener: Listener<'_>,
    interval: Interval,
    split: TimeSplit,
) -> sqlx::Result<Vec<PerPeriod<Ranking<Artist>>>> {
    let rows = ranking_rows(
        db,
        listener,
        interval,
        split,
        ItemKind::Artist,
        Metric::Number,
        None,
    )
    .await?;
    let artists = catalog::artists(db, &item_ids(&rows)).await?;
    Ok(group_ranking(split, rows, &artists))
}

pub(super) async fn tracks_with_album(
    db: &PgPool,
    ids: &[String],
) -> sqlx::Result<HashMap<String, TrackWithAlbum>> {
    let tracks = catalog::tracks(db, ids).await?;
    let album_ids: Vec<_> = tracks
        .values()
        .map(|track| track.album_id.clone())
        .collect();
    let albums = catalog::albums(db, &album_ids).await?;
    Ok(tracks
        .into_iter()
        .filter_map(|(id, track)| {
            let album = albums.get(&track.album_id)?.clone();
            Some((id, TrackWithAlbum { track, album }))
        })
        .collect())
}

pub async fn songs_per(
    db: impl PgExecutor<'_>,
    listener: Listener<'_>,
    interval: Interval,
    split: TimeSplit,
) -> sqlx::Result<Vec<PerPeriod<SongCount>>> {
    let rows = sqlx::query!(
        r#"SELECT time_bucket(played_at, $4, $5) AS bucket, count(*) AS "count!",
                  count(DISTINCT track_id) AS "differents!"
           FROM plays
           WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3
           GROUP BY 1 ORDER BY 1"#,
        listener.user_id,
        interval.start,
        interval.end,
        listener.timezone,
        split.as_str(),
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            per_period(
                split,
                row.bucket,
                SongCount {
                    count: row.count,
                    differents: row.differents,
                },
            )
        })
        .collect())
}

pub async fn time_per(
    db: impl PgExecutor<'_>,
    listener: Listener<'_>,
    interval: Interval,
    split: TimeSplit,
) -> sqlx::Result<Vec<PerPeriod<TimeListened>>> {
    let rows = sqlx::query!(
        r#"SELECT time_bucket(played_at, $4, $5) AS bucket, sum(duration_ms) AS "duration_ms!"
           FROM plays
           WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3
           GROUP BY 1 ORDER BY 1"#,
        listener.user_id,
        interval.start,
        interval.end,
        listener.timezone,
        split.as_str(),
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            per_period(
                split,
                row.bucket,
                TimeListened {
                    duration_ms: row.duration_ms,
                },
            )
        })
        .collect())
}

/// Average release year of the albums played. Albums without a release year are
/// left out.
pub async fn average_release_year(
    db: impl PgExecutor<'_>,
    listener: Listener<'_>,
    interval: Interval,
    split: TimeSplit,
) -> sqlx::Result<Vec<PerPeriod<AverageReleaseYear>>> {
    let rows = sqlx::query!(
        r#"SELECT time_bucket(played_at, $4, $5) AS bucket, count(*) AS "count!",
                  avg(substring(release_date FROM '^\d{4}')::integer)::float8 AS "year!"
           FROM plays JOIN albums ON albums.id = album_id
           WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3
             AND release_date ~ '^\d{4}'
           GROUP BY 1 ORDER BY 1"#,
        listener.user_id,
        interval.start,
        interval.end,
        listener.timezone,
        split.as_str(),
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let value = AverageReleaseYear {
                year: row.year,
                count: row.count,
            };
            per_period(split, row.bucket, value)
        })
        .collect())
}

pub async fn featurings(
    db: impl PgExecutor<'_>,
    listener: Listener<'_>,
    interval: Interval,
    split: TimeSplit,
) -> sqlx::Result<Vec<PerPeriod<Featurings>>> {
    let rows = sqlx::query!(
        r#"SELECT time_bucket(played_at, $4, $5) AS bucket, count(*) AS "count!",
                  count(*) FILTER (WHERE cardinality(artist_ids) = 1) AS "one!",
                  count(*) FILTER (WHERE cardinality(artist_ids) = 2) AS "two!",
                  count(*) FILTER (WHERE cardinality(artist_ids) = 3) AS "three!",
                  count(*) FILTER (WHERE cardinality(artist_ids) = 4) AS "four!",
                  count(*) FILTER (WHERE cardinality(artist_ids) = 5) AS "five!",
                  sum(cardinality(artist_ids)) AS "total_artists!",
                  avg(cardinality(artist_ids))::float8 AS "average!"
           FROM plays
           WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3
           GROUP BY 1 ORDER BY 1"#,
        listener.user_id,
        interval.start,
        interval.end,
        listener.timezone,
        split.as_str(),
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let value = Featurings {
                by_artist_count: [row.one, row.two, row.three, row.four, row.five],
                total_artists: row.total_artists,
                count: row.count,
                average: row.average,
            };
            per_period(split, row.bucket, value)
        })
        .collect())
}

/// Listening by hour of the day, in the user's metric. Hours without plays are
/// left out.
pub async fn by_hour(
    db: impl PgExecutor<'_>,
    listener: Listener<'_>,
    interval: Interval,
) -> sqlx::Result<Vec<HourCount>> {
    sqlx::query_as!(
        HourCount,
        r#"SELECT extract(hour FROM played_at AT TIME ZONE $4)::integer AS "hour!",
                  sum(CASE $5 WHEN 'duration' THEN duration_ms ELSE 1 END) AS "count!"
           FROM plays
           WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3
           GROUP BY 1 ORDER BY 1"#,
        listener.user_id,
        interval.start,
        interval.end,
        listener.timezone,
        listener.metric.as_str(),
    )
    .fetch_all(db)
    .await
}

/// The most played items, by the user's metric.
pub async fn top(
    db: &PgPool,
    listener: Listener<'_>,
    interval: Interval,
    kind: ItemKind,
    offset: i64,
    limit: i64,
) -> sqlx::Result<Vec<TopItem>> {
    let rows = sqlx::query!(
        r#"WITH listened AS (
             SELECT CASE $4 WHEN 'track' THEN track_id WHEN 'album' THEN album_id
                            ELSE primary_artist_id END AS item_id,
                    track_id, album_id, primary_artist_id, duration_ms, played_at, id
             FROM plays
             WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3
         ), items AS (
             SELECT item_id, count(*) AS count, sum(duration_ms) AS duration_ms,
                    count(DISTINCT track_id) AS differents,
                    (array_agg(track_id ORDER BY played_at, id))[1] AS track_id,
                    (array_agg(album_id ORDER BY played_at, id))[1] AS album_id,
                    (array_agg(primary_artist_id ORDER BY played_at, id))[1] AS artist_id,
                    sum(count(*)) OVER ()::bigint AS total_count,
                    sum(sum(duration_ms)) OVER ()::bigint AS total_duration_ms
             FROM listened GROUP BY item_id
         )
         SELECT item_id AS "item_id!", count AS "count!", duration_ms AS "duration_ms!",
                differents AS "differents!", track_id AS "track_id!", album_id AS "album_id!",
                artist_id AS "artist_id!", total_count AS "total_count!",
                total_duration_ms AS "total_duration_ms!"
         FROM items
         WHERE item_id IS NOT NULL AND album_id IS NOT NULL AND artist_id IS NOT NULL
         ORDER BY CASE $5 WHEN 'duration' THEN duration_ms ELSE count END DESC, item_id
         OFFSET $6 LIMIT $7"#,
        listener.user_id,
        interval.start,
        interval.end,
        kind.as_str(),
        listener.metric.as_str(),
        offset,
        limit,
    )
    .fetch_all(db)
    .await?;

    let track_ids: Vec<_> = rows.iter().map(|row| row.track_id.clone()).collect();
    let album_ids: Vec<_> = rows.iter().map(|row| row.album_id.clone()).collect();
    let artist_ids: Vec<_> = rows.iter().map(|row| row.artist_id.clone()).collect();
    let tracks = catalog::tracks(db, &track_ids).await?;
    let albums = catalog::albums(db, &album_ids).await?;
    let artists = catalog::artists(db, &artist_ids).await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(TopItem {
                track: tracks.get(&row.track_id)?.clone(),
                album: albums.get(&row.album_id)?.clone(),
                artist: artists.get(&row.artist_id)?.clone(),
                id: row.item_id,
                count: row.count,
                duration_ms: row.duration_ms,
                differents: row.differents,
                total_count: row.total_count,
                total_duration_ms: row.total_duration_ms,
            })
        })
        .collect())
}

/// The most played items of each hour of the day, by number of plays.
pub async fn best_of_hour(
    db: &PgPool,
    listener: Listener<'_>,
    interval: Interval,
    kind: ItemKind,
) -> sqlx::Result<Vec<BestOfHour>> {
    let rows = sqlx::query!(
        r#"WITH counted AS (
             SELECT extract(hour FROM played_at AT TIME ZONE $4)::integer AS hour,
                    CASE $5 WHEN 'track' THEN track_id WHEN 'album' THEN album_id
                            ELSE primary_artist_id END AS item_id,
                    count(*) AS count
             FROM plays
             WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3
             GROUP BY 1, 2
         ), ranked AS (
             SELECT *, sum(count) OVER (PARTITION BY hour)::bigint AS total,
                    row_number() OVER (PARTITION BY hour ORDER BY count DESC, item_id) AS place
             FROM counted
         )
         SELECT hour AS "hour!", item_id AS "item_id!", count AS "count!", total AS "total!"
         FROM ranked WHERE place <= $6 AND item_id IS NOT NULL
         ORDER BY hour, place"#,
        listener.user_id,
        interval.start,
        interval.end,
        listener.timezone,
        kind.as_str(),
        ITEMS_PER_HOUR,
    )
    .fetch_all(db)
    .await?;

    let ids: Vec<_> = rows.iter().map(|row| row.item_id.clone()).collect();
    let items: HashMap<String, Item> = match kind {
        ItemKind::Track => wrap(catalog::tracks(db, &ids).await?, Item::Track),
        ItemKind::Album => wrap(catalog::albums(db, &ids).await?, Item::Album),
        ItemKind::Artist => wrap(catalog::artists(db, &ids).await?, Item::Artist),
    };
    let mut hours: Vec<BestOfHour> = Vec::new();
    for row in rows {
        if hours.last().is_none_or(|last| last.hour != row.hour) {
            hours.push(BestOfHour {
                hour: row.hour,
                total: row.total,
                items: Vec::new(),
            });
        }
        if let (Some(hour), Some(item)) = (hours.last_mut(), items.get(&row.item_id)) {
            hour.items.push(Counted {
                item: item.clone(),
                count: row.count,
            });
        }
    }
    Ok(hours)
}

fn wrap<T>(items: HashMap<String, T>, item: impl Fn(T) -> Item) -> HashMap<String, Item> {
    items
        .into_iter()
        .map(|(id, value)| (id, item(value)))
        .collect()
}

/// The longest runs of plays without a break of more than ten minutes, longest
/// first.
pub async fn longest_sessions(
    db: &PgPool,
    user_id: Uuid,
    interval: Interval,
) -> sqlx::Result<Vec<Session>> {
    let rows = sqlx::query!(
        r#"WITH gaps AS (
             SELECT *, extract(epoch FROM played_at - lag(
                        played_at + make_interval(secs => duration_ms / 1000.0)
                    ) OVER in_order) * 1000 AS gap_ms
             FROM plays
             WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3
             WINDOW in_order AS (ORDER BY played_at, id)
         ), numbered AS (
             SELECT *, count(*) FILTER (WHERE gap_ms IS NULL OR gap_ms > $4::float8)
                    OVER (ORDER BY played_at, id) AS session
             FROM gaps
         ), longest AS (
             SELECT session, max(played_at) - min(played_at) AS length
             FROM numbered GROUP BY session ORDER BY length DESC, session LIMIT $5
         )
         SELECT session AS "session!",
                (extract(epoch FROM length) * 1000)::bigint AS "length_ms!",
                id, track_id, album_id, primary_artist_id, artist_ids, duration_ms, played_at,
                gap_ms::bigint AS gap_ms
         FROM longest JOIN numbered USING (session)
         ORDER BY length DESC, session, played_at, id"#,
        user_id,
        interval.start,
        interval.end,
        SESSION_BREAK_MS,
        LONGEST_SESSIONS,
    )
    .fetch_all(db)
    .await?;

    let ids: Vec<_> = rows.iter().map(|row| row.track_id.clone()).collect();
    let tracks = catalog::tracks(db, &ids).await?;
    let mut sessions: Vec<Session> = Vec::new();
    let mut current = None;
    for row in rows {
        if current != Some(row.session) {
            current = Some(row.session);
            sessions.push(Session {
                length_ms: row.length_ms,
                plays: Vec::new(),
            });
        }
        if let Some(session) = sessions.last_mut() {
            session.plays.push(SessionPlay {
                track: tracks.get(&row.track_id).cloned(),
                gap_ms: row.gap_ms,
                play: Play {
                    id: row.id,
                    track_id: row.track_id,
                    album_id: row.album_id,
                    primary_artist_id: row.primary_artist_id,
                    artist_ids: row.artist_ids,
                    duration_ms: row.duration_ms,
                    played_at: row.played_at,
                },
            });
        }
    }
    Ok(sessions)
}

/// Place of an item among all the user has played, by number of plays. Returns
/// `None` when the user has no plays.
pub async fn rank(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    kind: ItemKind,
    item_id: &str,
) -> sqlx::Result<Option<Rank>> {
    let rows = sqlx::query!(
        r#"WITH counted AS (
             SELECT CASE $2 WHEN 'track' THEN track_id WHEN 'album' THEN album_id
                            ELSE primary_artist_id END AS item_id,
                    count(*) AS count
             FROM plays WHERE user_id = $1 GROUP BY 1
         ), ranked AS (
             SELECT item_id, count, row_number() OVER (ORDER BY count DESC, item_id) - 1 AS index,
                    count(*) OVER () AS items
             FROM counted WHERE item_id IS NOT NULL
         ), wanted AS (
             SELECT max(index) FILTER (WHERE item_id = $3) AS index FROM ranked
         )
         SELECT item_id AS "item_id!", count AS "count!", items AS "items!", wanted.index
         FROM ranked CROSS JOIN wanted
         WHERE ranked.index >= greatest(coalesce(wanted.index, 0) - 1, 0)
         ORDER BY ranked.index LIMIT 3"#,
        user_id,
        kind.as_str(),
        item_id,
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .first()
        .map(|first| (first.index, first.items))
        .map(|(index, items)| Rank {
            index,
            is_first: index == Some(0),
            is_last: index == Some(items - 1),
            around: rows
                .into_iter()
                .map(|row| RankedItem {
                    id: row.item_id,
                    count: row.count,
                })
                .collect(),
        }))
}
