//! Imports the database of the original application, as a background job.

use std::time::Duration;

use mongodb::Database;
use shared::import::ImportKind;
use tokio::sync::watch;
use uuid::Uuid;

use super::import::{JobError, run_in_background};
use crate::{
    api::ApiError,
    server::{
        db::import_jobs,
        error::mongo_error_kind,
        mongo_import::{self, ImportError, Progress},
        secret::Secret,
        state::AppState,
    },
};

const REPORT_EVERY: Duration = Duration::from_millis(500);

/// Checks the source and starts the import. Only for admins, because it brings
/// in all users. The connection string is dropped when the import ends.
pub async fn start(
    state: &AppState,
    admin_id: Uuid,
    connection_string: Secret,
) -> Result<Uuid, ApiError> {
    let source = mongo_import::connect(connection_string.expose()).await?;
    mongo_import::check_source(&source).await?;
    let job_id = import_jobs::create(&state.db, admin_id, ImportKind::MongoDb, 0, &[])
        .await?
        .ok_or(ApiError::AlreadyImporting)?;
    run_in_background(
        state,
        admin_id,
        job_id,
        ImportKind::MongoDb,
        import(state.clone(), job_id, source),
    );
    Ok(job_id)
}

async fn import(state: AppState, job_id: Uuid, source: Database) -> Result<(), JobError> {
    let (progress, updates) = watch::channel(Progress {
        current: 0,
        total: 0,
    });
    let import = async {
        let result = mongo_import::run(&source, &state.db, |now| {
            progress.send_replace(now);
        })
        .await;
        // Ends the reports.
        drop(progress);
        result
    };
    let (result, reported) = tokio::join!(import, report_progress(&state, job_id, updates));
    let report = result.map_err(|error| {
        JobError::Mongo(match error {
            ImportError::Source(error) => {
                format!("cannot read from MongoDB: {}", mongo_error_kind(&error))
            }
            error => error.to_string(),
        })
    })?;
    tracing::info!(%job_id, ?report, "MongoDB import finished");
    Ok(reported?)
}

async fn report_progress(
    state: &AppState,
    job_id: Uuid,
    mut updates: watch::Receiver<Progress>,
) -> sqlx::Result<()> {
    let number = |count| i32::try_from(count).unwrap_or(i32::MAX);
    while updates.changed().await.is_ok() {
        let now = *updates.borrow_and_update();
        import_jobs::set_progress(&state.db, job_id, number(now.current), number(now.total))
            .await?;
        tokio::time::sleep(REPORT_EVERY).await;
    }
    // The last change may have come during the pause.
    let last = *updates.borrow();
    import_jobs::set_progress(&state.db, job_id, number(last.current), number(last.total)).await
}
