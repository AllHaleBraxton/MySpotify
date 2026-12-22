//! Listens.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::catalog::TrackDetails;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Play {
    pub id: i64,
    pub track_id: String,
    pub album_id: Option<String>,
    pub primary_artist_id: Option<String>,
    pub artist_ids: Vec<String>,
    pub duration_ms: i32,
    pub played_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub play: Play,
    #[serde(flatten)]
    pub details: TrackDetails,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FirstAndLast<T> {
    pub first: T,
    pub last: T,
}
