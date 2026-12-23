//! Imports of listening history. Export files are uploaded with a form to
//! `/import/privacy` or `/import/full-privacy`, backups of the original
//! application to `/import/mongodb`.

use leptos::{prelude::*, server_fn::codec::Json};
use shared::import::{ImportJob, UnknownAccounts};
use uuid::Uuid;

use super::Answer;
#[cfg(feature = "ssr")]
use crate::server::{
    call::answer,
    db::import_jobs,
    jobs::{import, import_mongo},
    secret::Secret,
};

#[server(input = Json)]
pub async fn imports() -> Answer<Vec<ImportJob>> {
    answer(async |call| {
        let user = call.user().await?;
        Ok(import_jobs::list(&call.state.db, user.id).await?)
    })
    .await
}

/// Continues a failed import. One from a running MongoDB has to be started
/// again.
#[server(input = Json)]
pub async fn retry_import(job_id: Uuid) -> Answer<()> {
    answer(async |call| {
        let user = call.user().await?;
        import::retry(&call.state, user.id, job_id).await
    })
    .await
}

/// Gives up on a failed import and deletes its files.
#[server(input = Json)]
pub async fn remove_import(job_id: Uuid) -> Answer<()> {
    answer(async |call| {
        let user = call.user().await?;
        import::remove(&call.state, user.id, job_id).await
    })
    .await
}

/// Imports the database of the original application. The connection string is
/// used once: it is not stored, logged or returned.
#[server(input = Json)]
pub async fn import_from_mongodb(
    connection_string: String,
    unknown: UnknownAccounts,
) -> Answer<Uuid> {
    let connection_string = Secret::new(connection_string);
    answer(async |call| {
        let admin = call.admin().await?;
        import_mongo::start_from_database(&call.state, admin.id, connection_string, unknown).await
    })
    .await
}
