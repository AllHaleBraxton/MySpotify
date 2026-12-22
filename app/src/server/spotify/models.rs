//! What Spotify sends. Only the fields that are stored are read. Many have
//! defaults, because Spotify removes fields from time to time.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use shared::catalog::{Album, Artist, Image, Track};

#[derive(Debug, Deserialize)]
pub struct Profile {
    pub id: String,
    pub display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Page<T> {
    #[serde(default = "Vec::new")]
    pub items: Vec<T>,
    pub next: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PlayedTrack {
    pub track: TrackObject,
    pub played_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct SearchResult {
    pub tracks: Page<TrackObject>,
}

#[derive(Debug, Deserialize)]
pub struct PlaylistObject {
    pub id: String,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub images: Vec<Image>,
    pub owner: Reference,
}

#[derive(Debug, Deserialize)]
pub struct Created {
    pub id: String,
}

/// Files from the listener's own device have no id.
#[derive(Debug, Deserialize)]
pub struct Reference {
    pub id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TrackObject {
    id: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    name: String,
    album: Reference,
    artists: Vec<Reference>,
    #[serde(default = "one")]
    disc_number: i32,
    #[serde(default = "one")]
    track_number: i32,
    #[serde(default)]
    duration_ms: i32,
    #[serde(default)]
    explicit: bool,
    #[serde(default)]
    is_local: bool,
    preview_url: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    external_urls: Map<String, Value>,
    #[serde(default, deserialize_with = "or_default")]
    href: String,
    #[serde(default, deserialize_with = "or_default")]
    uri: String,
}

impl TrackObject {
    /// `None` for tracks that are not in Spotify's catalog.
    pub fn into_track(self) -> Option<Track> {
        let artist_ids: Vec<_> = self
            .artists
            .into_iter()
            .filter_map(|artist| artist.id)
            .collect();
        if artist_ids.is_empty() {
            return None;
        }
        Some(Track {
            id: self.id?,
            name: self.name,
            album_id: self.album.id?,
            artist_ids,
            disc_number: self.disc_number,
            track_number: self.track_number,
            duration_ms: self.duration_ms,
            explicit: self.explicit,
            is_local: self.is_local,
            preview_url: self.preview_url,
            external_urls: Value::Object(self.external_urls),
            href: self.href,
            uri: self.uri,
        })
    }
}

#[derive(Debug, Deserialize)]
pub struct AlbumObject {
    id: String,
    #[serde(default, deserialize_with = "or_default")]
    name: String,
    #[serde(default, deserialize_with = "or_default")]
    album_type: String,
    #[serde(default)]
    artists: Vec<Reference>,
    #[serde(default, deserialize_with = "or_default")]
    genres: Vec<String>,
    #[serde(default, deserialize_with = "or_default")]
    images: Vec<Image>,
    #[serde(default, deserialize_with = "or_default")]
    copyrights: Vec<Value>,
    #[serde(default, deserialize_with = "or_default")]
    external_urls: Map<String, Value>,
    #[serde(default, deserialize_with = "or_default")]
    href: String,
    #[serde(default, deserialize_with = "or_default")]
    uri: String,
    #[serde(default, deserialize_with = "or_default")]
    release_date: String,
    #[serde(default, deserialize_with = "or_default")]
    release_date_precision: String,
}

impl From<AlbumObject> for Album {
    fn from(album: AlbumObject) -> Self {
        Self {
            id: album.id,
            name: album.name,
            album_type: album.album_type,
            artist_ids: album
                .artists
                .into_iter()
                .filter_map(|artist| artist.id)
                .collect(),
            genres: album.genres,
            images: album.images,
            copyrights: Value::Array(album.copyrights),
            external_urls: Value::Object(album.external_urls),
            href: album.href,
            uri: album.uri,
            release_date: album.release_date,
            release_date_precision: album.release_date_precision,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ArtistObject {
    id: String,
    #[serde(default, deserialize_with = "or_default")]
    name: String,
    #[serde(default, deserialize_with = "or_default")]
    genres: Vec<String>,
    #[serde(default, deserialize_with = "or_default")]
    images: Vec<Image>,
    #[serde(default, deserialize_with = "or_default")]
    external_urls: Map<String, Value>,
    #[serde(default, deserialize_with = "or_default")]
    href: String,
    #[serde(default, deserialize_with = "or_default")]
    uri: String,
}

impl From<ArtistObject> for Artist {
    fn from(artist: ArtistObject) -> Self {
        Self {
            id: artist.id,
            name: artist.name,
            genres: artist.genres,
            images: artist.images,
            external_urls: Value::Object(artist.external_urls),
            href: artist.href,
            uri: artist.uri,
        }
    }
}

/// Reads `null` as the default value.
fn or_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(
    input: D,
) -> Result<T, D::Error> {
    Option::deserialize(input).map(Option::unwrap_or_default)
}

fn one() -> i32 {
    1
}
