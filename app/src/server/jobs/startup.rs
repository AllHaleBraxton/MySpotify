//! What happens once when the server starts.

use shared::user::Account;

use super::poller;
use crate::server::{
    db::{catalog, import_jobs, repair, users},
    spotify::{SpotifyError, ingest},
    state::AppState,
};

const DUPLICATE_SECONDS: i32 = 30;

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

    let Some(admin) = accounts.iter().find(|account| account.admin) else {
        return Ok(());
    };
    let mut conn = state.db.acquire().await?;

    let ids = repair::missing_tracks(&mut *conn).await?;
    let tracks = ingest::tracks(state, admin.id, &ids).await?;
    catalog::insert_tracks(&mut conn, &tracks).await?;
    repair::complete_plays(&mut *conn).await?;

    let ids = repair::missing_albums(&mut *conn).await?;
    let albums = ingest::albums(state, admin.id, &ids).await?;
    catalog::insert_albums(&mut conn, &albums).await?;

    let ids = repair::missing_artists(&mut *conn).await?;
    let artists = ingest::artists(state, admin.id, &ids).await?;
    catalog::insert_artists(&mut conn, &artists).await?;

    let repaired = tracks.len() + albums.len() + artists.len();
    if repaired > 0 {
        tracing::info!(repaired, "fetched missing tracks, albums and artists");
    }
    Ok(())
}
