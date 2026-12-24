//! Fetches the albums and artists of tracks that are about to be stored.

use std::time::Duration;

use shared::catalog::{Album, Artist, Track};
use uuid::Uuid;

use super::SpotifyError;
use crate::server::{db::catalog, state::AppState};

const ATTEMPTS: u32 = 3;
const RETRY_AFTER: Duration = Duration::from_secs(3);

/// What has to be stored before plays of some tracks.
#[derive(Debug, Default)]
pub struct Missing {
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
}

/// Those of the tracks that are not stored, each once.
pub async fn new_tracks(state: &AppState, tracks: &[Track]) -> Result<Vec<Track>, SpotifyError> {
    let ids: Vec<_> = tracks.iter().map(|track| track.id.clone()).collect();
    let unknown = catalog::unknown_tracks(&state.db, &ids).await?;
    let mut new: Vec<Track> = Vec::new();
    for track in tracks {
        if unknown.contains(&track.id) && !new.iter().any(|other| other.id == track.id) {
            new.push(track.clone());
        }
    }
    Ok(new)
}

/// Albums or artists that Spotify does not return are left out. The repair at
/// the next start asks for them again.
pub async fn missing(
    state: &AppState,
    user_id: Uuid,
    tracks: &[Track],
) -> Result<Missing, SpotifyError> {
    let new_tracks = new_tracks(state, tracks).await?;
    for track in &new_tracks {
        tracing::info!(name = track.name, "storing new track");
    }

    let album_ids: Vec<_> = tracks.iter().map(|track| track.album_id.clone()).collect();
    let albums = albums(
        state,
        user_id,
        &catalog::unknown_albums(&state.db, &album_ids).await?,
    )
    .await?;

    let artist_ids: Vec<_> = tracks
        .iter()
        .flat_map(|track| &track.artist_ids)
        .chain(albums.iter().flat_map(|album| &album.artist_ids))
        .cloned()
        .collect();
    let artists = artists(
        state,
        user_id,
        &catalog::unknown_artists(&state.db, &artist_ids).await?,
    )
    .await?;

    state.metrics.ingested_tracks(user_id, new_tracks.len());
    Ok(Missing {
        tracks: new_tracks,
        albums,
        artists,
    })
}

pub async fn tracks(
    state: &AppState,
    user_id: Uuid,
    ids: &[String],
) -> Result<Vec<Track>, SpotifyError> {
    let client = state.spotify.as_user(&state.db, user_id);
    let mut found = Vec::new();
    for id in ids {
        found.extend(fetch("track", id, || client.track(id)).await?);
    }
    state.metrics.ingested_tracks(user_id, found.len());
    Ok(found)
}

pub async fn albums(
    state: &AppState,
    user_id: Uuid,
    ids: &[String],
) -> Result<Vec<Album>, SpotifyError> {
    let client = state.spotify.as_user(&state.db, user_id);
    let mut found = Vec::new();
    for id in ids {
        found.extend(fetch("album", id, || client.album(id)).await?);
    }
    state.metrics.ingested_albums(user_id, found.len());
    Ok(found)
}

pub async fn artists(
    state: &AppState,
    user_id: Uuid,
    ids: &[String],
) -> Result<Vec<Artist>, SpotifyError> {
    let client = state.spotify.as_user(&state.db, user_id);
    let mut found = Vec::new();
    for id in ids {
        found.extend(fetch("artist", id, || client.artist(id)).await?);
    }
    state.metrics.ingested_artists(user_id, found.len());
    Ok(found)
}

/// One item that Spotify cannot return must not hold up all others, so it is
/// skipped after a few attempts.
async fn fetch<T, F>(
    kind: &str,
    id: &str,
    mut request: impl FnMut() -> F,
) -> Result<Option<T>, SpotifyError>
where
    F: Future<Output = Result<Option<T>, SpotifyError>>,
{
    let mut attempt = 1;
    loop {
        let error = match request().await {
            Ok(Some(item)) => return Ok(Some(item)),
            Ok(None) => {
                tracing::warn!(kind, id, "Spotify does not know this item");
                return Ok(None);
            }
            Err(
                error @ (SpotifyError::LoginRequired
                | SpotifyError::RateLimited { .. }
                | SpotifyError::Database(_)),
            ) => return Err(error),
            Err(error) => error,
        };
        if attempt == ATTEMPTS || !error.is_temporary() {
            tracing::warn!(kind, id, %error, "item skipped for now");
            return Ok(None);
        }
        attempt += 1;
        tokio::time::sleep(RETRY_AFTER).await;
    }
}
