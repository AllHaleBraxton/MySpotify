//! Imports the database of the original application, as a background job: from
//! an uploaded backup, or from a running MongoDB. Only for admins, because it
//! brings in all users.

use std::time::Duration;

use shared::import::{ImportJob, ImportKind, UnknownAccounts};
use tokio::sync::watch;
use uuid::Uuid;

use super::{
    import::{self, JobError, run_in_background},
    uploads::Uploads,
};
use crate::{
    api::ApiError,
    server::{
        db::{import_jobs, users},
        error::mongo_error_kind,
        mongo_archive::{Archive, ArchiveError},
        mongo_import::{self, ImportError, Progress, Redirect},
        mongo_source::Source,
        secret::Secret,
        state::AppState,
    },
};

const REPORT_EVERY: Duration = Duration::from_millis(500);

/// Checks the backup and starts the import. The backup contains the Spotify
/// tokens of all users, so it is deleted when the import succeeds.
pub async fn start_from_backup(
    state: &AppState,
    admin_id: Uuid,
    files: Uploads,
    unknown: UnknownAccounts,
) -> Result<Uuid, ApiError> {
    let source = open(state, files.names()).await?;
    let redirect = mongo_import::match_accounts(&source, &state.db, admin_id, unknown).await?;
    let job_id = import_jobs::create(&state.db, admin_id, ImportKind::MongoDb, 0, files.names())
        .await?
        .ok_or(ApiError::AlreadyImporting)?;
    files.keep();
    import_jobs::remember_choice(&state.db, job_id, unknown).await?;
    run(state, admin_id, job_id, source, redirect);
    Ok(job_id)
}

/// Checks the database and starts the import. The connection string is not
/// stored, and dropped when the import ends.
pub async fn start_from_database(
    state: &AppState,
    admin_id: Uuid,
    connection_string: Secret,
    unknown: UnknownAccounts,
) -> Result<Uuid, ApiError> {
    let source = Source::connect(connection_string.expose()).await?;
    source.check().await?;
    let redirect = mongo_import::match_accounts(&source, &state.db, admin_id, unknown).await?;
    let job_id = import_jobs::create(&state.db, admin_id, ImportKind::MongoDb, 0, &[])
        .await?
        .ok_or(ApiError::AlreadyImporting)?;
    run(state, admin_id, job_id, source, redirect);
    Ok(job_id)
}

/// Starts again from the beginning, which skips what is already here.
pub(super) async fn retry(
    state: &AppState,
    user_id: Uuid,
    job: &ImportJob,
    files: &[String],
) -> Result<(), ApiError> {
    let user = users::get(&state.db, user_id).await?;
    if !user.is_some_and(|user| user.admin) {
        return Err(ApiError::NotAdmin);
    }
    let source = match open(state, files).await {
        Err(ImportError::Archive(ArchiveError::Damaged)) => {
            import::remove(state, user_id, job.id).await?;
            return Err(ApiError::UnreadableBackup);
        }
        source => source?,
    };
    let unknown = import_jobs::choice(&state.db, job.id).await?;
    let redirect = mongo_import::match_accounts(&source, &state.db, user_id, unknown).await?;
    import::restart(state, job.id).await?;
    run(state, user_id, job.id, source, redirect);
    Ok(())
}

async fn open(state: &AppState, files: &[String]) -> Result<Source, ImportError> {
    let [file] = files else {
        return Err(ArchiveError::Damaged.into());
    };
    let source = Source::Backup(Archive::open(state.config.import_dir.join(file)).await?);
    source.check().await?;
    Ok(source)
}

fn run(state: &AppState, admin_id: Uuid, job_id: Uuid, source: Source, redirect: Option<Redirect>) {
    run_in_background(
        state,
        admin_id,
        job_id,
        ImportKind::MongoDb,
        import(state.clone(), job_id, source, redirect),
    );
}

async fn import(
    state: AppState,
    job_id: Uuid,
    source: Source,
    redirect: Option<Redirect>,
) -> Result<(), JobError> {
    let (progress, updates) = watch::channel(Progress {
        current: 0,
        total: 0,
    });
    let import = async {
        let result = mongo_import::run(&source, &state.db, redirect, |now| {
            progress.send_replace(now);
        })
        .await;
        // Ends the reports.
        drop(progress);
        result
    };
    let (result, reported) = tokio::join!(import, report_progress(&state, job_id, updates));
    let report = result.map_err(|error| match error {
        // The driver's own message is not logged.
        ImportError::Database(error) => JobError::MongoDb(mongo_error_kind(&error)),
        error => error.into(),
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
