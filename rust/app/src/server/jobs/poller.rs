//! Asks Spotify every two minutes what each user has listened to.

use std::time::Duration;

use chrono::{Duration as Span, Utc};
use shared::catalog::Track;
use uuid::Uuid;

use crate::server::{
    db::{
        plays::{self, NewPlay, Poll},
        users,
    },
    spotify::{SpotifyError, ingest},
    state::AppState,
};

const EVERY: Duration = Duration::from_secs(120);
/// Spotify can report plays late, so each poll looks back a little further.
const OVERLAP: Span = Span::hours(2);
/// Spotify can report one play twice with slightly different times.
const SAME_PLAY: Span = Span::seconds(30);

pub async fn run(state: AppState) {
    loop {
        poll_everyone(&state).await;
        tokio::time::sleep(EVERY).await;
    }
}

/// A user whose poll fails does not hold up the others.
pub async fn poll_everyone(state: &AppState) {
    let accounts = match users::accounts(&state.db).await {
        Ok(accounts) => accounts,
        Err(error) => {
            tracing::error!(%error, "cannot list users to poll");
            return;
        }
    };
    for account in accounts {
        match poll_user(state, account.id).await {
            Ok(new_plays) => tracing::info!(user = account.username, new_plays, "polled"),
            Err(SpotifyError::LoginRequired) => {
                // Already reported when the access ended.
                tracing::debug!(user = account.username, "not polled: must log in again");
            }
            Err(error @ SpotifyError::RateLimited { .. }) => {
                tracing::warn!(%error, "polling stopped until the next round");
                return;
            }
            Err(error) => tracing::error!(user = account.username, %error, "poll failed"),
        }
    }
}

/// Returns how many plays were new. Stores nothing on an error, so that the
/// next poll covers the same time again.
pub async fn poll_user(state: &AppState, user_id: Uuid) -> Result<u64, SpotifyError> {
    let last_poll = users::last_polled_at(&state.db, user_id)
        .await?
        .ok_or(SpotifyError::LoginRequired)?;
    let played = state
        .spotify
        .as_user(&state.db, user_id)
        .recently_played(last_poll - OVERLAP)
        .await?;
    let polled_at = Utc::now();
    if played.is_empty() {
        return Ok(0);
    }

    let mut tracks: Vec<Track> = Vec::new();
    let mut new_plays = Vec::new();
    for played in played {
        let Some(track) = played.track.into_track() else {
            continue;
        };
        let at = played.played_at;
        if !plays::exists_close_to(&state.db, user_id, &track.id, at, SAME_PLAY).await? {
            new_plays.push(NewPlay::of(user_id, &track, at));
            tracks.push(track);
        }
    }

    let missing = ingest::missing(state, user_id, &tracks).await?;
    let poll = Poll {
        tracks: missing.tracks,
        albums: missing.albums,
        artists: missing.artists,
        plays: new_plays,
    };
    let mut conn = state.db.acquire().await?;
    Ok(plays::record_poll(&mut conn, user_id, polled_at, &poll).await?)
}
