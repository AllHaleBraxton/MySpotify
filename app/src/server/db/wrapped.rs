//! Queries for Wrapped. Most of its numbers come from `stats`.

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use shared::stats::{Interval, SongCount};
use sqlx::PgExecutor;

use super::stats::Listener;

/// The current day where the user lives.
pub async fn today(db: impl PgExecutor<'_>, timezone: &str) -> sqlx::Result<NaiveDate> {
    sqlx::query_scalar!(
        r#"SELECT (now() AT TIME ZONE $1)::date AS "today!""#,
        timezone
    )
    .fetch_one(db)
    .await
}

/// From the start of a month up to and including November, in the user's time
/// zone.
pub async fn interval(
    db: impl PgExecutor<'_>,
    timezone: &str,
    year: i32,
    first_month: i32,
) -> sqlx::Result<Interval> {
    let row = sqlx::query!(
        r#"SELECT make_timestamp($2, $3, 1, 0, 0, 0) AT TIME ZONE $1 AS "start!",
                  make_timestamp($2, 12, 1, 0, 0, 0) AT TIME ZONE $1 AS "end!""#,
        timezone,
        year,
        first_month,
    )
    .fetch_one(db)
    .await?;
    Ok(Interval {
        // Intervals leave out their ends, but a play at midnight on the
        // first day counts. PostgreSQL stores microseconds.
        start: row.start - TimeDelta::microseconds(1),
        end: row.end,
    })
}

/// The years with plays from January to November, newest first.
pub async fn years(
    db: impl PgExecutor<'_>,
    listener: Listener<'_>,
    until: DateTime<Utc>,
) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT extract(year FROM played_at AT TIME ZONE $2)::integer AS "year!"
           FROM plays
           WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at < $3
             AND extract(month FROM played_at AT TIME ZONE $2) < 12
           ORDER BY 1 DESC"#,
        listener.user_id,
        listener.timezone,
        until,
    )
    .fetch_all(db)
    .await
}

pub struct Totals {
    pub songs: SongCount,
    pub duration_ms: i64,
    pub artists: i64,
    pub new_artists: i64,
}

pub async fn totals(
    db: impl PgExecutor<'_>,
    listener: Listener<'_>,
    interval: Interval,
) -> sqlx::Result<Totals> {
    let row = sqlx::query!(
        r#"SELECT count(*) AS "count!", count(DISTINCT track_id) AS "differents!",
                  coalesce(sum(duration_ms), 0) AS "duration_ms!",
                  count(DISTINCT primary_artist_id) AS "artists!",
                  (SELECT count(*) FROM (
                      SELECT FROM plays
                      WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at < $3
                        AND primary_artist_id IS NOT NULL
                      GROUP BY primary_artist_id HAVING min(played_at) > $2
                  ) discovered) AS "new_artists!"
           FROM plays
           WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3"#,
        listener.user_id,
        interval.start,
        interval.end,
    )
    .fetch_one(db)
    .await?;
    Ok(Totals {
        songs: SongCount {
            count: row.count,
            differents: row.differents,
        },
        duration_ms: row.duration_ms,
        artists: row.artists,
        new_artists: row.new_artists,
    })
}

/// The genres of the artists played, by the user's metric. An artist with
/// several genres counts for each of them.
pub async fn top_genres(
    db: impl PgExecutor<'_>,
    listener: Listener<'_>,
    interval: Interval,
    limit: i64,
) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar!(
        r#"SELECT genre AS "genre!"
           FROM plays JOIN artists ON artists.id = primary_artist_id
                CROSS JOIN LATERAL unnest(genres) AS genre
           WHERE user_id = $1 AND NOT blacklisted_by_artist AND played_at > $2 AND played_at < $3
           GROUP BY genre
           ORDER BY sum(CASE $4 WHEN 'duration' THEN duration_ms ELSE 1 END) DESC, genre
           LIMIT $5"#,
        listener.user_id,
        interval.start,
        interval.end,
        listener.metric.as_str(),
        limit,
    )
    .fetch_all(db)
    .await
}
