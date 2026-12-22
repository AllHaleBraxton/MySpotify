//! Tracks, albums and artists, as Spotify describes them.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub url: String,
    #[serde(default)]
    pub height: Option<i32>,
    #[serde(default)]
    pub width: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub genres: Vec<String>,
    pub images: Vec<Image>,
    pub external_urls: Value,
    pub href: String,
    pub uri: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub album_type: String,
    /// The first one is the primary artist.
    pub artist_ids: Vec<String>,
    pub genres: Vec<String>,
    pub images: Vec<Image>,
    pub copyrights: Value,
    pub external_urls: Value,
    pub href: String,
    pub uri: String,
    /// `1999`, `1999-12` or `1999-12-31`, depending on the precision.
    pub release_date: String,
    pub release_date_precision: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub album_id: String,
    /// The first one is the primary artist.
    pub artist_ids: Vec<String>,
    pub disc_number: i32,
    pub track_number: i32,
    pub duration_ms: i32,
    pub explicit: bool,
    pub is_local: bool,
    pub preview_url: Option<String>,
    pub external_urls: Value,
    pub href: String,
    pub uri: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlbumWithArtists {
    pub album: Album,
    pub artists: Vec<Artist>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackWithAlbum {
    pub track: Track,
    pub album: Album,
}

/// The album is missing when Spotify has not returned it yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackDetails {
    pub track: Track,
    pub album: Option<Album>,
    pub artists: Vec<Artist>,
}
