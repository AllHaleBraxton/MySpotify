//! Finds and removes inconsistent rows.

use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// Tracks that were played but are not stored.
pub async fn missing_tracks(db: impl PgExecutor<'_>) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar!(
        "SELECT DISTINCT track_id FROM plays
         WHERE NOT EXISTS (SELECT 1 FROM tracks WHERE id = track_id)"
    )
    .fetch_all(db)
    .await
}

/// Albums that a stored track belongs to but are not stored.
pub async fn missing_albums(db: impl PgExecutor<'_>) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar!(
        "SELECT DISTINCT album_id FROM tracks
         WHERE NOT EXISTS (SELECT 1 FROM albums WHERE id = album_id)"
    )
    .fetch_all(db)
    .await
}

/// Artists of a stored album or track that are not stored.
pub async fn missing_artists(db: impl PgExecutor<'_>) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar!(
        r#"SELECT artist_id AS "artist_id!"
           FROM (SELECT artist_id FROM album_artists UNION SELECT artist_id FROM track_artists) used
           WHERE NOT EXISTS (SELECT 1 FROM artists WHERE id = artist_id)"#
    )
    .fetch_all(db)
    .await
}

/// Copies album, artists and duration to plays that were stored before their
/// track was known. Returns how many plays were completed.
pub async fn complete_plays(db: impl PgExecutor<'_>) -> sqlx::Result<u64> {
    let result = sqlx::query!(
        "UPDATE plays
         SET album_id = known.album_id, primary_artist_id = known.artist_ids[1],
             artist_ids = known.artist_ids, duration_ms = known.duration_ms,
             blacklisted_by_artist = EXISTS (
                 SELECT 1 FROM user_blacklisted_artists banned
                 WHERE banned.user_id = plays.user_id AND banned.artist_id = known.artist_ids[1]
             )
         FROM (
             SELECT id, album_id, duration_ms, ARRAY(
                 SELECT artist_id FROM track_artists WHERE track_id = tracks.id ORDER BY position
             ) AS artist_ids
             FROM tracks
         ) known
         WHERE plays.track_id = known.id
           AND (plays.album_id IS NULL OR plays.primary_artist_id IS NULL)
           AND cardinality(known.artist_ids) > 0"
    )
    .execute(db)
    .await?;
    Ok(result.rows_affected())
}

/// Deletes plays that start less than `seconds` after the previous play of the
/// same track.
pub async fn delete_close_duplicates(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    seconds: i32,
) -> sqlx::Result<u64> {
    let result = sqlx::query!(
        "DELETE FROM plays WHERE id IN (
             SELECT id FROM (
                 SELECT id, played_at - lag(played_at) OVER (
                     PARTITION BY track_id ORDER BY played_at
                 ) AS gap
                 FROM plays WHERE user_id = $1
             ) gaps
             WHERE gap < make_interval(secs => $2)
         )",
        user_id,
        f64::from(seconds),
    )
    .execute(db)
    .await?;
    Ok(result.rows_affected())
}

/// Deletes tracks without plays, then albums without tracks, then artists
/// without either.
pub async fn delete_orphans(conn: &mut PgConnection) -> sqlx::Result<()> {
    sqlx::query!(
        "DELETE FROM tracks WHERE NOT EXISTS (SELECT 1 FROM plays WHERE track_id = tracks.id)"
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "DELETE FROM albums WHERE NOT EXISTS (SELECT 1 FROM tracks WHERE album_id = albums.id)"
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "DELETE FROM artists
         WHERE NOT EXISTS (SELECT 1 FROM album_artists WHERE artist_id = artists.id)
           AND NOT EXISTS (SELECT 1 FROM track_artists WHERE artist_id = artists.id)"
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}
