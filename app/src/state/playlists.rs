//! Filling Spotify playlists from statistics.

use leptos::{prelude::*, task::spawn_local};
use shared::{
    playlist::{PlaylistRequest, PlaylistSource, PlaylistTarget},
    stats::{AffinityMode, Interval},
};
use uuid::Uuid;

use super::State;
use crate::api::playlists;

/// Which tracks to add, before the user has said how many.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaylistDraft {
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
    TopOfArtist {
        artist_id: String,
        count: i64,
    },
    Tracks(Vec<String>),
}

impl PlaylistDraft {
    /// The proposed number of tracks. `None` if the tracks are already chosen.
    pub fn count(&self) -> Option<i64> {
        match self {
            Self::Top { count, .. }
            | Self::Affinity { count, .. }
            | Self::TopOfArtist { count, .. } => Some(*count),
            Self::Tracks(_) => None,
        }
    }

    pub fn into_source(self, count: i64) -> PlaylistSource {
        match self {
            Self::Top { interval, .. } => PlaylistSource::Top { interval, count },
            Self::Affinity {
                interval,
                user_ids,
                mode,
                ..
            } => PlaylistSource::Affinity {
                interval,
                count,
                user_ids,
                mode,
            },
            Self::TopOfArtist { artist_id, .. } => PlaylistSource::TopOfArtist { artist_id, count },
            Self::Tracks(ids) => PlaylistSource::Tracks { ids },
        }
    }
}

impl State {
    pub fn load_playlists(self) {
        spawn_local(async move {
            let answer = playlists::playlists().await;
            self.check(&answer);
            match answer {
                Ok(playlists) => self.playlists.set(Some(playlists)),
                Err(error) => self.error(format!("Could not load your playlists. {error}")),
            }
        });
    }

    /// Closes the playlist dialog when it worked.
    pub fn fill_playlist(
        self,
        target: PlaylistTarget,
        source: PlaylistSource,
        finished: impl FnOnce() + 'static,
    ) {
        spawn_local(async move {
            let answer = playlists::fill_playlist(PlaylistRequest { target, source }).await;
            self.check(&answer);
            finished();
            match answer {
                Ok(()) => {
                    self.playlist_draft.set(None);
                    self.success("Added to the playlist");
                    self.load_playlists();
                }
                Err(error) => self.error(format!("Could not fill the playlist. {error}")),
            }
        });
    }
}
