//! How a user listened to one track, album or artist, over all time.
//!
//! These include plays of blacklisted artists: the user asked for this item.

use std::collections::HashMap;

use shared::{
    catalog::{Album, Track, TrackWithAlbum},
    play::{FirstAndLast, HistoryEntry, Play},
    stats::{BestPeriod, Counted, HourListening, ItemKind, Period, SongCount, TimeSplit},
};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use super::{catalog, plays, stats};

const BEST_PERIODS: i64 = 2;

/// Number of plays, and of different tracks played.
pub async fn totals(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    kind: ItemKind,
    item_id: &str,
) -> sqlx::Result<SongCount> {
    sqlx::query_as!(
        SongCount,
        r#"SELECT count(*) AS "count!", count(DISTINCT track_id) AS "differents!"
           FROM plays
           WHERE user_id = $1
             AND CASE $2 WHEN 'track' THEN track_id = $3 WHEN 'album' THEN album_id = $3
                         ELSE primary_artist_id = $3 END"#,
        user_id,
        kind.as_str(),
        item_id,
    )
    .fetch_one(db)
    .await
}

/// Newest first.
pub async fn recent_plays(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    track_id: &str,
    limit: i64,
) -> sqlx::Result<Vec<Play>> {
    sqlx::query_as!(
        Play,
        "SELECT id, track_id, album_id, primary_artist_id, artist_ids, duration_ms, played_at
         FROM plays WHERE user_id = $1 AND track_id = $2
         ORDER BY played_at DESC, id DESC LIMIT $3",
        user_id,
        track_id,
        limit,
    )
    .fetch_all(db)
    .await
}

/// `None` when the item was never played, or its tracks are not stored yet.
pub async fn first_and_last(
    db: &PgPool,
    user_id: Uuid,
    kind: ItemKind,
    item_id: &str,
) -> sqlx::Result<Option<FirstAndLast<HistoryEntry>>> {
    let ends = sqlx::query_as!(
        Play,
        r#"WITH item_plays AS (
             SELECT plays.* FROM plays JOIN tracks ON tracks.id = track_id
             WHERE user_id = $1
               AND CASE $2 WHEN 'track' THEN track_id = $3 WHEN 'album' THEN plays.album_id = $3
                           ELSE primary_artist_id = $3 END
         )
         SELECT id AS "id!", track_id AS "track_id!", album_id, primary_artist_id,
                artist_ids AS "artist_ids!", duration_ms AS "duration_ms!", played_at AS "played_at!"
         FROM (
             (SELECT 0 AS place, * FROM item_plays ORDER BY played_at, id LIMIT 1)
             UNION ALL
             (SELECT 1 AS place, * FROM item_plays ORDER BY played_at DESC, id DESC LIMIT 1)
         ) ends
         ORDER BY place"#,
        user_id,
        kind.as_str(),
        item_id,
    )
    .fetch_all(db)
    .await?;
    let mut ends = plays::with_details(db, ends).await?.into_iter();
    Ok(ends
        .next()
        .zip(ends.next())
        .map(|(first, last)| FirstAndLast { first, last }))
}

/// The months with the most plays, best first.
pub async fn best_months(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    timezone: &str,
    kind: ItemKind,
    item_id: &str,
) -> sqlx::Result<Vec<BestPeriod>> {
    let rows = sqlx::query!(
        r#"SELECT time_bucket(played_at, $4, 'month') AS "month!", count(*) AS "count!",
                  sum(count(*)) OVER ()::bigint AS "total!"
           FROM plays
           WHERE user_id = $1
             AND CASE $2 WHEN 'track' THEN track_id = $3 WHEN 'album' THEN album_id = $3
                         ELSE primary_artist_id = $3 END
           GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT $5"#,
        user_id,
        kind.as_str(),
        item_id,
        timezone,
        BEST_PERIODS,
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let period = Period::new(TimeSplit::Month, row.month)?;
            Some(BestPeriod {
                period,
                count: row.count,
                total: row.total,
            })
        })
        .collect())
}

/// Listening to an artist by hour of the day. Hours without plays are left out.
pub async fn artist_by_hour(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    timezone: &str,
    artist_id: &str,
) -> sqlx::Result<Vec<HourListening>> {
    sqlx::query_as!(
        HourListening,
        r#"SELECT extract(hour FROM played_at AT TIME ZONE $3)::integer AS "hour!",
                  count(*) AS "count!", sum(duration_ms) AS "duration_ms!"
           FROM plays WHERE user_id = $1 AND primary_artist_id = $2
           GROUP BY 1 ORDER BY 1"#,
        user_id,
        artist_id,
        timezone,
    )
    .fetch_all(db)
    .await
}

/// The most played tracks of an artist.
pub async fn top_tracks_of_artist(
    db: &PgPool,
    user_id: Uuid,
    artist_id: &str,
    limit: i64,
) -> sqlx::Result<Vec<Counted<TrackWithAlbum>>> {
    let rows = sqlx::query_as!(
        CountRow,
        r#"SELECT track_id AS id, count(*) AS "count!" FROM plays
           WHERE user_id = $1 AND primary_artist_id = $2
           GROUP BY track_id ORDER BY 2 DESC, 1 LIMIT $3"#,
        user_id,
        artist_id,
        limit,
    )
    .fetch_all(db)
    .await?;
    let tracks = stats::tracks_with_album(db, &row_ids(&rows)).await?;
    Ok(resolve(rows, &tracks))
}

/// The most played albums of an artist.
pub async fn top_albums_of_artist(
    db: &PgPool,
    user_id: Uuid,
    artist_id: &str,
    limit: i64,
) -> sqlx::Result<Vec<Counted<Album>>> {
    let rows = sqlx::query_as!(
        CountRow,
        r#"SELECT albums.id, count(*) AS "count!" FROM plays JOIN albums ON albums.id = album_id
           WHERE user_id = $1 AND primary_artist_id = $2
           GROUP BY albums.id ORDER BY 2 DESC, 1 LIMIT $3"#,
        user_id,
        artist_id,
        limit,
    )
    .fetch_all(db)
    .await?;
    let albums = catalog::albums(db, &row_ids(&rows)).await?;
    Ok(resolve(rows, &albums))
}

/// Every track of an album that the user played, most played first.
pub async fn tracks_of_album(
    db: &PgPool,
    user_id: Uuid,
    album_id: &str,
) -> sqlx::Result<Vec<Counted<Track>>> {
    let rows = sqlx::query_as!(
        CountRow,
        r#"SELECT track_id AS id, count(*) AS "count!" FROM plays
           WHERE user_id = $1 AND album_id = $2
           GROUP BY track_id ORDER BY 2 DESC, 1"#,
        user_id,
        album_id,
    )
    .fetch_all(db)
    .await?;
    let tracks = catalog::tracks(db, &row_ids(&rows)).await?;
    Ok(resolve(rows, &tracks))
}

struct CountRow {
    id: String,
    count: i64,
}

fn row_ids(rows: &[CountRow]) -> Vec<String> {
    rows.iter().map(|row| row.id.clone()).collect()
}

fn resolve<T: Clone>(rows: Vec<CountRow>, items: &HashMap<String, T>) -> Vec<Counted<T>> {
    rows.into_iter()
        .filter_map(|row| {
            Some(Counted {
                item: items.get(&row.id)?.clone(),
                count: row.count,
            })
        })
        .collect()
}
