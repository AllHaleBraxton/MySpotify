//! Asks Spotify every five minutes what each user has listened to.

use std::time::Duration;

use chrono::{Duration as Span, Utc};
use shared::catalog::Track;
use uuid::Uuid;

use super::startup;
use crate::server::{
    db::{
        plays::{self, NewPlay, Poll},
        users,
    },
    spotify::{
        SpotifyError,
        ingest::{self, Missing},
    },
    state::AppState,
};

/// Spotify remembers the last 50 plays, far more than fit into this time.
const EVERY: Duration = Duration::from_secs(300);
/// Spotify can report plays late, so each poll looks back a little further.
const OVERLAP: Span = Span::hours(2);
/// Spotify can report one play twice with slightly different times.
const SAME_PLAY: Span = Span::seconds(30);

pub async fn run(state: AppState) {
    loop {
        poll_everyone(&state).await;
        startup::complete_data(&state).await;
        tokio::time::sleep(EVERY).await;
    }
}

/// A user whose poll fails does not hold up the others. The messages follow the
/// original, because its users look for them in the container's log.
pub async fn poll_everyone(state: &AppState) {
    let accounts = match users::accounts(&state.db).await {
        Ok(accounts) => accounts,
        Err(error) => {
            tracing::error!(%error, "cannot list users to poll");
            return;
        }
    };
    let users = accounts.len();
    tracing::info!("[DbLoop] starting for {users} user{}", plural(users == 1));
    for account in accounts {
        // Names come from Spotify and must not be able to forge lines of the log.
        let user = account.username.replace(char::is_control, " ");
        tracing::info!("[{user}]: refreshing...");
        match poll_user(state, account.id).await {
            Ok(0) => tracing::info!("[{user}]: no new music"),
            Ok(new) => tracing::info!("[{user}]: imported {new} new play{}", plural(new == 1)),
            Err(SpotifyError::LoginRequired) => {
                tracing::warn!("[{user}]: not refreshed, must log in to Spotify again");
            }
            Err(error @ SpotifyError::RateLimited { .. }) => {
                tracing::warn!(%error, "polling stopped until the next round");
                return;
            }
            Err(error) => tracing::error!(%error, "[{user}]: poll failed"),
        }
    }
}

fn plural(is_one: bool) -> &'static str {
    if is_one { "" } else { "s" }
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
        let repeated = new_plays.iter().any(|play: &NewPlay| {
            play.track_id == track.id && (play.played_at - at).abs() < SAME_PLAY
        });
        if !repeated
            && !plays::exists_close_to(&state.db, user_id, &track.id, at, SAME_PLAY).await?
        {
            new_plays.push(NewPlay::of(user_id, &track, at));
            tracks.push(track);
        }
    }

    let missing = match ingest::missing(state, user_id, &tracks).await {
        // Spotify remembers only 50 plays, so they cannot wait for hours.
        Err(error @ SpotifyError::RateLimited { wait, .. }) => {
            tracing::warn!(%error, "storing plays without new albums and artists for now");
            state.fetch_again_after(Some(wait));
            Missing {
                tracks: ingest::new_tracks(state, &tracks).await?,
                ..Missing::default()
            }
        }
        missing => missing?,
    };
    let poll = Poll {
        tracks: missing.tracks,
        albums: missing.albums,
        artists: missing.artists,
        plays: new_plays,
    };
    let mut conn = state.db.acquire().await?;
    Ok(plays::record_poll(&mut conn, user_id, polled_at, &poll).await?)
}
