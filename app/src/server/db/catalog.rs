//! Tracks, albums and artists.

use std::collections::HashMap;

use serde_json::Value;
use shared::catalog::{Album, AlbumWithArtists, Artist, Image, Track, TrackDetails};
use sqlx::{PgConnection, PgExecutor, PgPool, types::Json};

use super::records;

/// Stores artists that are not stored yet. Returns how many were new.
pub async fn insert_artists(conn: &mut PgConnection, artists: &[Artist]) -> sqlx::Result<u64> {
    let result = sqlx::query!(
        "INSERT INTO artists (id, name, genres, images, external_urls, href, uri)
         SELECT id, name, genres, images, external_urls, href, uri
         FROM jsonb_to_recordset($1) AS input (
             id text, name text, genres text[], images jsonb, external_urls jsonb, href text, uri text
         )
         ON CONFLICT DO NOTHING",
        records(artists)?,
    )
    .execute(conn)
    .await?;
    Ok(result.rows_affected())
}

/// Stores albums that are not stored yet. Returns how many were new.
pub async fn insert_albums(conn: &mut PgConnection, albums: &[Album]) -> sqlx::Result<u64> {
    sqlx::query_scalar!(
        r#"WITH input AS (
             SELECT * FROM jsonb_to_recordset($1) AS input (
                 id text, name text, album_type text, artist_ids text[], genres text[], images jsonb,
                 copyrights jsonb, external_urls jsonb, href text, uri text, release_date text,
                 release_date_precision text
             )
         ), inserted AS (
             INSERT INTO albums (id, name, album_type, genres, images, copyrights, external_urls,
                                 href, uri, release_date, release_date_precision)
             SELECT id, name, album_type, genres, images, copyrights, external_urls,
                    href, uri, release_date, release_date_precision
             FROM input
             ON CONFLICT DO NOTHING
             RETURNING id
         ), linked AS (
             INSERT INTO album_artists (album_id, position, artist_id)
             SELECT input.id, ordinality - 1, artist_id
             FROM input
             JOIN inserted ON inserted.id = input.id
             CROSS JOIN unnest(artist_ids) WITH ORDINALITY AS artist (artist_id, ordinality)
             ON CONFLICT DO NOTHING
         )
         SELECT count(*) AS "count!" FROM inserted"#,
        records(albums)?,
    )
    .fetch_one(conn)
    .await
    .map(i64::cast_unsigned)
}

/// Stores tracks that are not stored yet. Returns how many were new.
pub async fn insert_tracks(conn: &mut PgConnection, tracks: &[Track]) -> sqlx::Result<u64> {
    sqlx::query_scalar!(
        r#"WITH input AS (
             SELECT * FROM jsonb_to_recordset($1) AS input (
                 id text, name text, album_id text, artist_ids text[], disc_number integer,
                 track_number integer, duration_ms integer, explicit boolean, is_local boolean,
                 preview_url text, external_urls jsonb, href text, uri text
             )
         ), inserted AS (
             INSERT INTO tracks (id, name, album_id, disc_number, track_number, duration_ms,
                                 explicit, is_local, preview_url, external_urls, href, uri)
             SELECT id, name, album_id, disc_number, track_number, duration_ms,
                    explicit, is_local, preview_url, external_urls, href, uri
             FROM input
             ON CONFLICT DO NOTHING
             RETURNING id
         ), linked AS (
             INSERT INTO track_artists (track_id, position, artist_id)
             SELECT input.id, ordinality - 1, artist_id
             FROM input
             JOIN inserted ON inserted.id = input.id
             CROSS JOIN unnest(artist_ids) WITH ORDINALITY AS artist (artist_id, ordinality)
             ON CONFLICT DO NOTHING
         )
         SELECT count(*) AS "count!" FROM inserted"#,
        records(tracks)?,
    )
    .fetch_one(conn)
    .await
    .map(i64::cast_unsigned)
}

/// The ids that are not stored yet.
pub async fn unknown_tracks(db: impl PgExecutor<'_>, ids: &[String]) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT id AS "id!" FROM unnest($1::text[]) AS wanted (id)
           WHERE NOT EXISTS (SELECT 1 FROM tracks WHERE tracks.id = wanted.id)"#,
        ids,
    )
    .fetch_all(db)
    .await
}

pub async fn unknown_albums(db: impl PgExecutor<'_>, ids: &[String]) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT id AS "id!" FROM unnest($1::text[]) AS wanted (id)
           WHERE NOT EXISTS (SELECT 1 FROM albums WHERE albums.id = wanted.id)"#,
        ids,
    )
    .fetch_all(db)
    .await
}

pub async fn unknown_artists(db: impl PgExecutor<'_>, ids: &[String]) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT id AS "id!" FROM unnest($1::text[]) AS wanted (id)
           WHERE NOT EXISTS (SELECT 1 FROM artists WHERE artists.id = wanted.id)"#,
        ids,
    )
    .fetch_all(db)
    .await
}

struct ArtistRow {
    id: String,
    name: String,
    genres: Vec<String>,
    images: Json<Vec<Image>>,
    external_urls: Value,
    href: String,
    uri: String,
}

impl From<ArtistRow> for Artist {
    fn from(row: ArtistRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            genres: row.genres,
            images: row.images.0,
            external_urls: row.external_urls,
            href: row.href,
            uri: row.uri,
        }
    }
}

struct AlbumRow {
    id: String,
    name: String,
    album_type: String,
    artist_ids: Vec<String>,
    genres: Vec<String>,
    images: Json<Vec<Image>>,
    copyrights: Value,
    external_urls: Value,
    href: String,
    uri: String,
    release_date: String,
    release_date_precision: String,
}

impl From<AlbumRow> for Album {
    fn from(row: AlbumRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            album_type: row.album_type,
            artist_ids: row.artist_ids,
            genres: row.genres,
            images: row.images.0,
            copyrights: row.copyrights,
            external_urls: row.external_urls,
            href: row.href,
            uri: row.uri,
            release_date: row.release_date,
            release_date_precision: row.release_date_precision,
        }
    }
}

/// Stored artists by id. Unknown ids are left out.
pub async fn artists(
    db: impl PgExecutor<'_>,
    ids: &[String],
) -> sqlx::Result<HashMap<String, Artist>> {
    let rows = sqlx::query_as!(
        ArtistRow,
        r#"SELECT id, name, genres, images AS "images: Json<Vec<Image>>", external_urls, href, uri
           FROM artists WHERE id = ANY($1)"#,
        ids,
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.id.clone(), row.into()))
        .collect())
}

/// Stored albums by id. Unknown ids are left out.
pub async fn albums(
    db: impl PgExecutor<'_>,
    ids: &[String],
) -> sqlx::Result<HashMap<String, Album>> {
    let rows = sqlx::query_as!(
        AlbumRow,
        r#"SELECT id, name, album_type, genres, images AS "images: Json<Vec<Image>>", copyrights,
                  external_urls, href, uri, release_date, release_date_precision,
                  ARRAY(
                      SELECT artist_id FROM album_artists WHERE album_id = albums.id ORDER BY position
                  ) AS "artist_ids!"
           FROM albums WHERE id = ANY($1)"#,
        ids,
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.id.clone(), row.into()))
        .collect())
}

/// Stored tracks by id. Unknown ids are left out.
pub async fn tracks(
    db: impl PgExecutor<'_>,
    ids: &[String],
) -> sqlx::Result<HashMap<String, Track>> {
    let rows = sqlx::query_as!(
        Track,
        r#"SELECT id, name, album_id, disc_number, track_number, duration_ms, explicit, is_local,
                  preview_url, external_urls, href, uri,
                  ARRAY(
                      SELECT artist_id FROM track_artists WHERE track_id = tracks.id ORDER BY position
                  ) AS "artist_ids!"
           FROM tracks WHERE id = ANY($1)"#,
        ids,
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id.clone(), row)).collect())
}

/// Stored tracks with their album and artists, by id.
pub async fn track_details(
    db: &PgPool,
    ids: &[String],
) -> sqlx::Result<HashMap<String, TrackDetails>> {
    let tracks = tracks(db, ids).await?;
    let album_ids: Vec<_> = tracks
        .values()
        .map(|track| track.album_id.clone())
        .collect();
    let artist_ids: Vec<_> = tracks
        .values()
        .flat_map(|track| track.artist_ids.iter().cloned())
        .collect();
    let albums = albums(db, &album_ids).await?;
    let artists = artists(db, &artist_ids).await?;
    Ok(tracks
        .into_iter()
        .map(|(id, track)| {
            let details = TrackDetails {
                album: albums.get(&track.album_id).cloned(),
                artists: pick(&artists, &track.artist_ids),
                track,
            };
            (id, details)
        })
        .collect())
}

/// The known items among `ids`, in the order of `ids`.
pub(super) fn pick<T: Clone>(items: &HashMap<String, T>, ids: &[String]) -> Vec<T> {
    ids.iter().filter_map(|id| items.get(id)).cloned().collect()
}

// Searches match the text literally, anywhere in the name, ignoring case.

pub async fn search_artists(db: &PgPool, text: &str) -> sqlx::Result<Vec<Artist>> {
    let ids = sqlx::query_scalar!(
        "SELECT id FROM artists WHERE strpos(lower(name), lower($1)) > 0 ORDER BY name, id",
        text,
    )
    .fetch_all(db)
    .await?;
    Ok(pick(&artists(db, &ids).await?, &ids))
}

pub async fn search_albums(db: &PgPool, text: &str) -> sqlx::Result<Vec<AlbumWithArtists>> {
    let ids = sqlx::query_scalar!(
        "SELECT id FROM albums WHERE strpos(lower(name), lower($1)) > 0 ORDER BY name, id",
        text,
    )
    .fetch_all(db)
    .await?;
    let albums = pick(&albums(db, &ids).await?, &ids);
    let artist_ids: Vec<_> = albums
        .iter()
        .flat_map(|album| album.artist_ids.iter().cloned())
        .collect();
    let artists = artists(db, &artist_ids).await?;
    Ok(albums
        .into_iter()
        .map(|album| AlbumWithArtists {
            artists: pick(&artists, &album.artist_ids),
            album,
        })
        .collect())
}

pub async fn search_tracks(db: &PgPool, text: &str) -> sqlx::Result<Vec<TrackDetails>> {
    let ids = sqlx::query_scalar!(
        "SELECT id FROM tracks WHERE strpos(lower(name), lower($1)) > 0 ORDER BY name, id",
        text,
    )
    .fetch_all(db)
    .await?;
    Ok(pick(&track_details(db, &ids).await?, &ids))
}
