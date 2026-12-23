//! Uploads of Spotify's export files, and of backups of the original's
//! database. A plain route, because server functions would have to hold the
//! files in memory.

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, Query, State, multipart::MultipartError},
    http::HeaderMap,
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};
use shared::import::{ImportKind, ImportStatus, UnknownAccounts};

use crate::{
    api::ApiError,
    server::{
        auth,
        db::import_jobs,
        jobs::{import, import_mongo, uploads::Uploads},
        state::AppState,
    },
};

/// Leaves room for what multipart adds around each file.
const ROOM_PER_FILE: usize = 4096;

/// What can be uploaded at once for one kind of import.
struct Limits {
    files: usize,
    file_bytes: usize,
    extension: &'static str,
}

const EXPORT: Limits = Limits {
    files: 50,
    file_bytes: 20 * 1024 * 1024,
    extension: "json",
};
const BACKUP: Limits = Limits {
    files: 1,
    file_bytes: 1024 * 1024 * 1024,
    extension: "archive",
};

impl Limits {
    fn body(&self) -> DefaultBodyLimit {
        DefaultBodyLimit::max(self.files * (self.file_bytes + ROOM_PER_FILE))
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/import/privacy",
            post(|state, query, headers, files| {
                upload(ImportKind::Privacy, state, query, headers, files)
            })
            .layer(EXPORT.body()),
        )
        .route(
            "/import/full-privacy",
            post(|state, query, headers, files| {
                upload(ImportKind::FullPrivacy, state, query, headers, files)
            })
            .layer(EXPORT.body()),
        )
        .route(
            "/import/mongodb",
            post(|state, query, headers, files| {
                upload(ImportKind::MongoDb, state, query, headers, files)
            })
            .layer(BACKUP.body()),
        )
}

#[derive(Deserialize)]
struct Choices {
    /// Only for MongoDB
    unknown: Option<UnknownAccounts>,
}

async fn upload(
    kind: ImportKind,
    State(state): State<AppState>,
    Query(choices): Query<Choices>,
    headers: HeaderMap,
    mut form: Multipart,
) -> Result<Json<Value>, ApiError> {
    // Before anything is written to the disk.
    let (user, limits) = match kind {
        // It brings in all users.
        ImportKind::MongoDb => (auth::require_admin(&state, &headers).await?, BACKUP),
        _ => (auth::require_session(&state, &headers).await?, EXPORT),
    };
    let jobs = import_jobs::list(&state.db, user.id).await?;
    if jobs.iter().any(|job| job.status == ImportStatus::Progress) {
        return Err(ApiError::AlreadyImporting);
    }

    let mut files = Uploads::new(&state.config.import_dir)
        .await
        .map_err(cannot_store)?;
    while let Some(mut field) = form.next_field().await.map_err(cannot_receive)? {
        if field.name() != Some("imports") || files.names().len() == limits.files {
            return Err(ApiError::Malformed);
        }
        let mut file = files.create(limits.extension).await.map_err(cannot_store)?;
        let mut size = 0;
        while let Some(bytes) = field.chunk().await.map_err(cannot_receive)? {
            size += bytes.len();
            if size > limits.file_bytes {
                return Err(ApiError::Malformed);
            }
            file.write(&bytes).await.map_err(cannot_store)?;
        }
        file.finish().await.map_err(cannot_store)?;
    }
    if files.names().is_empty() {
        return Err(ApiError::Malformed);
    }
    match kind {
        ImportKind::MongoDb => {
            let unknown = choices.unknown.unwrap_or(UnknownAccounts::Refuse);
            import_mongo::start_from_backup(&state, user.id, files, unknown).await?
        }
        _ => import::start(&state, user.id, kind, files).await?,
    };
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
