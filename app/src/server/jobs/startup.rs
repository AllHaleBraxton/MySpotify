//! What happens once when the server starts.

use shared::user::Account;
use uuid::Uuid;

use super::poller;
use crate::server::{
    db::{catalog, import_jobs, repair, users},
    spotify::{SpotifyError, ingest},
    state::AppState,
};

const DUPLICATE_SECONDS: i32 = 30;
/// Stored together, so that a pause does not lose everything fetched before.
const BATCH: usize = 10;

/// Has to finish before the first request, or a new import could be mistaken
/// for an interrupted one.
pub async fn prepare(state: &AppState) -> sqlx::Result<()> {
    let interrupted = import_jobs::fail_interrupted(&state.db).await?;
    if interrupted > 0 {
        tracing::warn!(interrupted, "imports were interrupted and can be retried");
    }
    if state.config.public_url.contains("spotify") {
        tracing::warn!("Spotify blocks applications with \"spotify\" in their address");
    }
    if state.config.offline_user.is_some() {
        tracing::warn!("OFFLINE_DEV_ID is set: anyone can log in without Spotify");
    }
    Ok(())
}

/// Repairs the data, then polls for as long as the server runs.
pub fn spawn_background_work(state: &AppState) {
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(error) = repair(&state).await {
            tracing::error!(%error, "data repair stopped");
        }
        poller::run(state).await;
    });
}

/// Fetches tracks, albums and artists that are missing, and deletes plays that
/// were recorded twice.
pub async fn repair(state: &AppState) -> Result<(), SpotifyError> {
    let accounts = users::accounts(&state.db).await?;
    for Account { id, username, .. } in &accounts {
        let deleted = repair::delete_close_duplicates(&state.db, *id, DUPLICATE_SECONDS).await?;
        if deleted > 0 {
            tracing::info!(user = username, deleted, "deleted plays recorded twice");
        }
    }

    fetch_missing(state, &accounts).await
}

/// Fetches what a pause of Spotify held up, once the pause is over.
pub async fn complete_data(state: &AppState) {
    if !state.must_fetch_again() {
        return;
    }
    let result = async {
        let accounts = users::accounts(&state.db).await?;
        fetch_missing(state, &accounts).await
    };
    match result.await {
        Ok(()) | Err(SpotifyError::RateLimited { .. }) => {}
        Err(error) => tracing::error!(%error, "cannot fetch what is missing"),
    }
}

async fn fetch_missing(state: &AppState, accounts: &[Account]) -> Result<(), SpotifyError> {
    let (admins, others): (Vec<_>, Vec<_>) = accounts.iter().partition(|account| account.admin);
    let mut result = Ok(());
    for account in admins.into_iter().chain(others) {
        result = fetch_missing_as(state, account.id).await;
        // The login of someone else may still work.
        if !matches!(result, Err(SpotifyError::LoginRequired)) {
            break;
        }
    }
    state.fetch_again_after(match result {
        Err(SpotifyError::RateLimited { wait, .. }) => Some(wait),
        _ => None,
    });
    result
}

async fn fetch_missing_as(state: &AppState, user_id: Uuid) -> Result<(), SpotifyError> {
    let mut conn = state.db.acquire().await?;

    let mut repaired = 0;
    for ids in repair::missing_tracks(&mut *conn).await?.chunks(BATCH) {
        let tracks = ingest::tracks(state, user_id, ids).await?;
        catalog::insert_tracks(&mut conn, &tracks).await?;
        repaired += tracks.len();
    }
    repair::complete_plays(&mut *conn).await?;

    for ids in repair::missing_albums(&mut *conn).await?.chunks(BATCH) {
        let albums = ingest::albums(state, user_id, ids).await?;
        catalog::insert_albums(&mut conn, &albums).await?;
        repaired += albums.len();
    }
    for ids in repair::missing_artists(&mut *conn).await?.chunks(BATCH) {
        let artists = ingest::artists(state, user_id, ids).await?;
        catalog::insert_artists(&mut conn, &artists).await?;
        repaired += artists.len();
    }

    if repaired > 0 {
        tracing::info!(repaired, "fetched missing tracks, albums and artists");
    }
    Ok(())
}
