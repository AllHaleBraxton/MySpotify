//! What single pages show, combined from several queries.

use serde::{Deserialize, Serialize};

use crate::{
    catalog::{Album, AlbumWithArtists, Artist, Track, TrackDetails, TrackWithAlbum},
    play::{FirstAndLast, HistoryEntry, Play},
    stats::{BestPeriod, Counted, HourListening, SongCount},
};

/// `None` when the user never played the item.
pub type IfPlayed<T> = Option<T>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtistPage {
    pub artist: Artist,
    pub listening: IfPlayed<ArtistListening>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtistListening {
    pub first_and_last: FirstAndLast<HistoryEntry>,
    pub top_tracks: Vec<Counted<TrackWithAlbum>>,
    pub top_albums: Vec<Counted<Album>>,
    pub best_months: Vec<BestPeriod>,
    pub total: SongCount,
    pub by_hour: Vec<HourListening>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlbumPage {
    pub album: Album,
    pub artists: Vec<Artist>,
    pub first_and_last: IfPlayed<FirstAndLast<HistoryEntry>>,
    pub tracks: Vec<Counted<Track>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackPage {
    pub track: Track,
    /// Missing when Spotify has not returned it yet.
    pub album: Option<Album>,
    pub artist: Option<Artist>,
    pub listening: IfPlayed<TrackListening>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackListening {
    pub first_and_last: FirstAndLast<HistoryEntry>,
    pub best_months: Vec<BestPeriod>,
    pub recent_plays: Vec<Play>,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchResults {
    pub artists: Vec<Artist>,
    pub tracks: Vec<TrackDetails>,
    pub albums: Vec<AlbumWithArtists>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionInfo {
    pub version: String,
    /// The original project has a newer release.
    pub update_available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotifyProfile {
    pub id: String,
    pub display_name: Option<String>,
}
