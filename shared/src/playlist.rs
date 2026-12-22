//! Playlists that the user makes from statistics.

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use validator::{Validate, ValidationError};

use crate::{
    catalog::Image,
    stats::{AffinityMode, Interval},
};

const MAX_TRACKS: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub images: Vec<Image>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaylistTarget {
    Existing { id: String },
    New { name: Option<String> },
}

/// Which tracks to add.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaylistSource {
    Top {
        interval: Interval,
        count: i64,
    },
    Affinity {
        interval: Interval,
        count: i64,
        user_ids: Vec<Uuid>,
        mode: AffinityMode,
    },
    Tracks {
        ids: Vec<String>,
    },
    TopOfArtist {
        artist_id: String,
        count: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Validate)]
pub struct PlaylistRequest {
    pub target: PlaylistTarget,
    #[validate(custom(function = "has_reasonable_size"))]
    pub source: PlaylistSource,
}

fn has_reasonable_size(source: &PlaylistSource) -> Result<(), ValidationError> {
    let valid = match source {
        PlaylistSource::Top { count, .. } | PlaylistSource::TopOfArtist { count, .. } => {
            in_limits(*count)
        }
        PlaylistSource::Affinity {
            count, user_ids, ..
        } => in_limits(*count) && !user_ids.is_empty(),
        PlaylistSource::Tracks { ids } => (1..=MAX_TRACKS).contains(&ids.len()),
    };
    valid
        .then_some(())
        .ok_or_else(|| ValidationError::new("size"))
}

fn in_limits(count: i64) -> bool {
    usize::try_from(count).is_ok_and(|count| (1..=MAX_TRACKS).contains(&count))
}
