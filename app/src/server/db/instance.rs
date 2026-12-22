//! Instance-wide preferences and the JWT signing key.

use shared::user::{GlobalPreferences, GlobalPreferencesUpdate};
use sqlx::PgExecutor;

pub async fn preferences(db: impl PgExecutor<'_>) -> sqlx::Result<GlobalPreferences> {
    sqlx::query_as!(
        GlobalPreferences,
        "SELECT allow_registrations, allow_affinity FROM global_preferences"
    )
    .fetch_one(db)
    .await
}

pub async fn update_preferences(
    db: impl PgExecutor<'_>,
    update: GlobalPreferencesUpdate,
) -> sqlx::Result<GlobalPreferences> {
    sqlx::query_as!(
        GlobalPreferences,
        "UPDATE global_preferences
         SET allow_registrations = coalesce($1, allow_registrations),
             allow_affinity = coalesce($2, allow_affinity)
         RETURNING allow_registrations, allow_affinity",
        update.allow_registrations,
        update.allow_affinity,
    )
    .fetch_one(db)
    .await
}

/// Returns the stored key. On the first call it stores `new_key` instead.
pub async fn jwt_key(db: impl PgExecutor<'_>, new_key: &str) -> sqlx::Result<String> {
    // The no-op update makes RETURNING give the existing row on conflict.
    sqlx::query_scalar!(
        "INSERT INTO private_data (jwt_private_key) VALUES ($1)
         ON CONFLICT (id) DO UPDATE SET jwt_private_key = private_data.jwt_private_key
         RETURNING jwt_private_key",
        new_key,
    )
    .fetch_one(db)
    .await
}
