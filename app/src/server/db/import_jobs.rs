//! State of history imports.

use shared::import::{ImportJob, ImportKind, ImportStatus, UnknownAccounts};
use sqlx::PgExecutor;
use uuid::Uuid;

use super::parse;

/// Starts a job. Returns `None` when the user already has one running.
pub async fn create(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    kind: ImportKind,
    total: i32,
    file_paths: &[String],
) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar!(
        "INSERT INTO import_jobs (user_id, kind, total, file_paths) VALUES ($1, $2, $3, $4)
         ON CONFLICT (user_id) WHERE status = 'progress' DO NOTHING
         RETURNING id",
        user_id,
        kind.as_str(),
        total,
        file_paths,
    )
    .fetch_optional(db)
    .await
}

/// The user's jobs, newest first.
pub async fn list(db: impl PgExecutor<'_>, user_id: Uuid) -> sqlx::Result<Vec<ImportJob>> {
    sqlx::query!(
        r#"SELECT id, user_id, kind, status, total, current, created_at,
                  cardinality(file_paths) > 0 AS "has_files!"
           FROM import_jobs WHERE user_id = $1 ORDER BY created_at DESC, id"#,
        user_id,
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|row| {
        Ok(ImportJob {
            id: row.id,
            user_id: row.user_id,
            kind: parse(&row.kind)?,
            status: parse(&row.status)?,
            total: row.total,
            current: row.current,
            has_files: row.has_files,
            created_at: row.created_at,
        })
    })
    .collect()
}

/// Uploaded files of a job, if it belongs to the user.
pub async fn file_paths(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    job_id: Uuid,
) -> sqlx::Result<Option<Vec<String>>> {
    sqlx::query_scalar!(
        "SELECT file_paths FROM import_jobs WHERE id = $1 AND user_id = $2",
        job_id,
        user_id,
    )
    .fetch_optional(db)
    .await
}

/// Keeps what a MongoDB import does with unknown accounts, for a retry.
pub async fn remember_choice(
    db: impl PgExecutor<'_>,
    job_id: Uuid,
    unknown: UnknownAccounts,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE import_jobs SET unknown_accounts = $2 WHERE id = $1",
        job_id,
        unknown.as_str(),
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn choice(db: impl PgExecutor<'_>, job_id: Uuid) -> sqlx::Result<UnknownAccounts> {
    let choice = sqlx::query_scalar!(
        "SELECT unknown_accounts FROM import_jobs WHERE id = $1",
        job_id
    )
    .fetch_one(db)
    .await?;
    choice.map_or(Ok(UnknownAccounts::Refuse), |choice| parse(&choice))
}

pub async fn set_progress(
    db: impl PgExecutor<'_>,
    job_id: Uuid,
    current: i32,
    total: i32,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE import_jobs SET current = $2, total = $3, updated_at = now() WHERE id = $1",
        job_id,
        current,
        total,
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Moves a job from one status to another. Returns whether it was in the first
/// one, so that two requests cannot both retry or clean up the same job.
pub async fn change_status(
    db: impl PgExecutor<'_>,
    job_id: Uuid,
    from: ImportStatus,
    to: ImportStatus,
) -> sqlx::Result<bool> {
    let result = sqlx::query!(
        "UPDATE import_jobs SET status = $3, updated_at = now() WHERE id = $1 AND status = $2",
        job_id,
        from.as_str(),
        to.as_str(),
    )
    .execute(db)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Imports run inside the server, so none can still be running when it starts.
pub async fn fail_interrupted(db: impl PgExecutor<'_>) -> sqlx::Result<u64> {
    let result = sqlx::query!(
        "UPDATE import_jobs SET status = 'failure', updated_at = now() WHERE status = 'progress'"
    )
    .execute(db)
    .await?;
    Ok(result.rows_affected())
}
