//! Uploads of Spotify's export files. A plain route, because server functions
//! would have to hold the files in memory.

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, State, multipart::MultipartError},
    http::HeaderMap,
    routing::post,
};
use serde_json::{Value, json};
use shared::import::{ImportKind, ImportStatus};

use crate::{
    api::ApiError,
    server::{
        auth,
        db::import_jobs,
        jobs::{import, uploads::Uploads},
        state::AppState,
    },
};

const MAX_FILES: usize = 50;
const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;
/// Leaves room for what multipart adds around each file.
const MAX_BODY_BYTES: usize = MAX_FILES * (MAX_FILE_BYTES + 4096);

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/import/privacy",
            post(|state, headers, files| upload(ImportKind::Privacy, state, headers, files)),
        )
        .route(
            "/import/full-privacy",
            post(|state, headers, files| upload(ImportKind::FullPrivacy, state, headers, files)),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

async fn upload(
    kind: ImportKind,
    State(state): State<AppState>,
    headers: HeaderMap,
    mut form: Multipart,
) -> Result<Json<Value>, ApiError> {
    // Before anything is written to the disk.
    let user = auth::require_session(&state, &headers).await?;
    let jobs = import_jobs::list(&state.db, user.id).await?;
    if jobs.iter().any(|job| job.status == ImportStatus::Progress) {
        return Err(ApiError::AlreadyImporting);
    }

    let mut files = Uploads::new(&state.config.import_dir)
        .await
        .map_err(cannot_store)?;
    while let Some(mut field) = form.next_field().await.map_err(cannot_receive)? {
        if field.name() != Some("imports") || files.names().len() == MAX_FILES {
            return Err(ApiError::Malformed);
        }
        let mut file = files.create().await.map_err(cannot_store)?;
        let mut size = 0;
        while let Some(bytes) = field.chunk().await.map_err(cannot_receive)? {
            size += bytes.len();
            if size > MAX_FILE_BYTES {
                return Err(ApiError::Malformed);
            }
            file.write(&bytes).await.map_err(cannot_store)?;
        }
        file.finish().await.map_err(cannot_store)?;
    }
    if files.names().is_empty() {
        return Err(ApiError::Malformed);
    }
    import::start(&state, user.id, kind, files).await?;
    Ok(Json(json!({ "code": "IMPORT_STARTED" })))
}

fn cannot_receive(error: MultipartError) -> ApiError {
    tracing::warn!(status = %error.status(), "an upload was cut off or is not valid");
    ApiError::Malformed
}

fn cannot_store(error: std::io::Error) -> ApiError {
    tracing::error!(%error, "cannot write to IMPORT_DIR");
    ApiError::Internal
}
