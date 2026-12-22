//! Listens: recording and history.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use shared::{
    catalog::{Album, Artist, Track},
    play::{HistoryEntry, Play},
    stats::Interval,
};
use sqlx::{Acquire, PgConnection, PgExecutor, PgPool};
use uuid::Uuid;

use super::{catalog, records};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NewPlay {
    pub user_id: Uuid,
    pub track_id: String,
    pub album_id: Option<String>,
    pub primary_artist_id: Option<String>,
    pub artist_ids: Vec<String>,
    pub duration_ms: i32,
    pub played_at: DateTime<Utc>,
}

impl NewPlay {
    pub fn of(user_id: Uuid, track: &Track, played_at: DateTime<Utc>) -> Self {
        Self {
            user_id,
            track_id: track.id.clone(),
            album_id: Some(track.album_id.clone()),
            primary_artist_id: track.artist_ids.first().cloned(),
            artist_ids: track.artist_ids.clone(),
            duration_ms: track.duration_ms,
            played_at,
        }
    }
}

/// Records plays, hides those of blacklisted artists, and moves back the users'
/// first listen if needed. A play that is already recorded is skipped, so this
/// can be repeated. Returns how many plays were new.
pub async fn insert(conn: &mut PgConnection, plays: &[NewPlay]) -> sqlx::Result<u64> {
    sqlx::query_scalar!(
        r#"WITH inserted AS (
             INSERT INTO plays (user_id, track_id, album_id, primary_artist_id, artist_ids,
                                duration_ms, played_at, blacklisted_by_artist)
             SELECT user_id, track_id, album_id, primary_artist_id, artist_ids, duration_ms, played_at,
                    EXISTS (
                        SELECT 1 FROM user_blacklisted_artists banned
                        WHERE banned.user_id = input.user_id
                          AND banned.artist_id = input.primary_artist_id
                    )
             FROM jsonb_to_recordset($1) AS input (
                 user_id uuid, track_id text, album_id text, primary_artist_id text,
                 artist_ids text[], duration_ms integer, played_at timestamptz
             )
             ON CONFLICT (user_id, track_id, played_at) DO NOTHING
             RETURNING user_id, played_at
         ), first_plays AS (
             UPDATE users SET first_listened_at = least(first_listened_at, first_play)
             FROM (SELECT user_id, min(played_at) AS first_play FROM inserted GROUP BY user_id) firsts
             WHERE users.id = firsts.user_id
         )
         SELECT count(*) AS "count!" FROM inserted"#,
        records(plays)?,
    )
    .fetch_one(conn)
    .await
    .map(i64::cast_unsigned)
}

/// What one poll of a user's recently played tracks found.
#[derive(Debug, Default)]
pub struct Poll {
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    pub plays: Vec<NewPlay>,
}

/// Stores a poll completely or, on an error, not at all. Returns how many plays
/// were new.
pub async fn record_poll(
    conn: &mut PgConnection,
    user_id: Uuid,
    polled_at: DateTime<Utc>,
    poll: &Poll,
) -> sqlx::Result<u64> {
    let mut tx = conn.begin().await?;
    catalog::insert_artists(&mut tx, &poll.artists).await?;
    catalog::insert_albums(&mut tx, &poll.albums).await?;
    catalog::insert_tracks(&mut tx, &poll.tracks).await?;
    let new_plays = insert(&mut tx, &poll.plays).await?;
    sqlx::query!(
        "UPDATE users SET last_polled_at = $2 WHERE id = $1",
        user_id,
        polled_at
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(new_plays)
}

/// Whether the user played the track less than `tolerance` before or after `at`.
pub async fn exists_close_to(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    track_id: &str,
    at: DateTime<Utc>,
    tolerance: Duration,
) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
             SELECT 1 FROM plays
             WHERE user_id = $1 AND track_id = $2 AND played_at > $3 AND played_at < $4
         ) AS "exists!""#,
        user_id,
        track_id,
        at - tolerance,
        at + tolerance,
    )
    .fetch_one(db)
    .await
}

/// Plays, newest first. Leaves out blacklisted artists and tracks that are not
/// stored yet.
pub async fn history(
    db: &PgPool,
    user_id: Uuid,
    interval: Option<Interval>,
    offset: i64,
    limit: i64,
) -> sqlx::Result<Vec<HistoryEntry>> {
    let plays = sqlx::query_as!(
        Play,
        "SELECT plays.id, track_id, plays.album_id, primary_artist_id, artist_ids,
                plays.duration_ms, played_at
         FROM plays JOIN tracks ON tracks.id = track_id
         WHERE user_id = $1 AND NOT blacklisted_by_artist
           AND played_at > coalesce($2::timestamptz, '-infinity') AND played_at < coalesce($3::timestamptz, 'infinity')
         ORDER BY played_at DESC, plays.id DESC
         OFFSET $4 LIMIT $5",
        user_id,
        interval.map(|interval| interval.start),
        interval.map(|interval| interval.end),
        offset,
        limit,
    )
    .fetch_all(db)
    .await?;
    with_details(db, plays).await
}

/// Adds track, album and artists. Drops plays whose track is not stored yet.
pub(super) async fn with_details(db: &PgPool, plays: Vec<Play>) -> sqlx::Result<Vec<HistoryEntry>> {
    let ids: Vec<_> = plays.iter().map(|play| play.track_id.clone()).collect();
    let details = catalog::track_details(db, &ids).await?;
    Ok(plays
        .into_iter()
        .filter_map(|play| {
            let details = details.get(&play.track_id)?.clone();
            Some(HistoryEntry { play, details })
        })
        .collect())
}
