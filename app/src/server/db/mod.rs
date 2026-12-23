//! PostgreSQL access. Each function runs one query, or several that belong
//! together. Functions that take `&mut PgConnection` can be combined in one
//! transaction.

use std::{error::Error, str::FromStr};

use sqlx::{PgPool, migrate::Migrator, postgres::PgPoolOptions};

pub mod affinity;
pub mod catalog;
pub mod import_jobs;
pub mod instance;
pub mod listening;
pub mod plays;
pub mod repair;
pub mod stats;
pub mod users;
pub mod wrapped;

pub static MIGRATOR: Migrator = sqlx::migrate!("../migrations");

/// Connects and brings the schema up to date.
pub async fn connect(database_url: &str) -> sqlx::Result<PgPool> {
    let pool = PgPoolOptions::new().connect(database_url).await?;
    MIGRATOR.run(&pool).await?;
    Ok(pool)
}

/// Reads a text column into an enum. The schema's CHECK constraints allow only
/// known values, so an error means the code and the schema disagree.
fn parse<T>(text: &str) -> sqlx::Result<T>
where
    T: FromStr<Err: Error + Send + Sync + 'static>,
{
    text.parse()
        .map_err(|error| sqlx::Error::Decode(Box::new(error)))
}

/// Rows as one JSON parameter, for `jsonb_to_recordset`.
fn records<T: serde::Serialize>(rows: &[T]) -> sqlx::Result<serde_json::Value> {
    serde_json::to_value(rows).map_err(|error| sqlx::Error::Encode(Box::new(error)))
}
