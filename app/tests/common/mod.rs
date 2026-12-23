//! Test data shared by the integration tests.
#![allow(dead_code, reason = "each test binary uses a part of this")]

pub mod backup;
pub mod log;
pub mod server;
pub mod spotify;

use app::server::db::{catalog, plays::NewPlay, users};
use chrono::{DateTime, Utc};
use serde_json::json;
use shared::catalog::{Album, Artist, Track};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

pub type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub fn time(text: &str) -> TestResult<DateTime<Utc>> {
    Ok(text.parse()?)
}

pub fn artist(id: &str) -> Artist {
    Artist {
        id: id.to_owned(),
        name: format!("Artist {id}"),
        genres: vec!["pop".to_owned(), "rock".to_owned()],
        images: Vec::new(),
        external_urls: json!({ "spotify": "https://open.test" }),
        href: String::new(),
        uri: format!("spotify:artist:{id}"),
    }
}

pub fn album(id: &str, artist_id: &str) -> Album {
    Album {
        id: id.to_owned(),
        name: format!("Album {id}"),
        album_type: "album".to_owned(),
        artist_ids: vec![artist_id.to_owned()],
        genres: Vec::new(),
        images: Vec::new(),
        copyrights: json!([]),
        external_urls: json!({}),
        href: String::new(),
        uri: format!("spotify:album:{id}"),
        release_date: "2001-09-11".to_owned(),
        release_date_precision: "day".to_owned(),
    }
}

pub fn track(id: &str, album_id: &str, artist_ids: &[&str]) -> Track {
    Track {
        id: id.to_owned(),
        name: format!("Track {id}"),
        album_id: album_id.to_owned(),
        artist_ids: artist_ids.iter().map(|&id| id.to_owned()).collect(),
        disc_number: 1,
        track_number: 2,
        duration_ms: 200_000,
        explicit: true,
        is_local: false,
        preview_url: None,
        external_urls: json!({}),
        href: String::new(),
        uri: format!("spotify:track:{id}"),
    }
}

pub fn play(user_id: Uuid, track: &Track, played_at: DateTime<Utc>) -> NewPlay {
    NewPlay {
        user_id,
        track_id: track.id.clone(),
        album_id: Some(track.album_id.clone()),
        primary_artist_id: track.artist_ids.first().cloned(),
        artist_ids: track.artist_ids.clone(),
        duration_ms: track.duration_ms,
        played_at,
    }
}

/// Two artists with one album each: `t1` and `t2` by `a1`, `t3` by `a2` with
/// `a1`.
pub async fn small_catalog(conn: &mut PgConnection) -> TestResult<[Track; 3]> {
    let tracks = [
        track("t1", "b1", &["a1"]),
        track("t2", "b1", &["a1"]),
        track("t3", "b2", &["a2", "a1"]),
    ];
    catalog::insert_artists(conn, &[artist("a1"), artist("a2")]).await?;
    catalog::insert_albums(conn, &[album("b1", "a1"), album("b2", "a2")]).await?;
    catalog::insert_tracks(conn, &tracks).await?;
    Ok(tracks)
}

pub async fn user(pool: &PgPool, name: &str) -> TestResult<Uuid> {
    Ok(users::create(pool, name, &format!("spotify-{name}")).await?)
}
