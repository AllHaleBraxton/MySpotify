//! All accounts, and the settings of the whole instance.

use leptos::{prelude::*, server_fn::codec::Json};
use shared::{
    pages::VersionInfo,
    user::{Account, GlobalPreferences, GlobalPreferencesUpdate},
};
use uuid::Uuid;

use super::{Answer, PublicToken};
#[cfg(feature = "ssr")]
use {
    super::ApiError,
    crate::server::{
        call::answer,
        db::{
            instance,
            users::{self, Merge},
        },
        github::VERSION,
        jobs::import,
    },
};

#[server(input = Json)]
pub async fn accounts(token: PublicToken) -> Answer<Vec<Account>> {
    answer(async |call| {
        call.guest(token).await?;
        Ok(users::accounts(&call.state.db).await?)
    })
    .await
}

#[server(input = Json)]
pub async fn set_admin(user_id: Uuid, admin: bool) -> Answer<()> {
    answer(async |call| {
        call.admin().await?;
        let db = &call.state.db;
        if users::get(db, user_id).await?.is_none() {
            return Err(ApiError::NotFound);
        }
        let mut conn = db.acquire().await?;
        if users::set_admin(&mut conn, user_id, admin).await? {
            Ok(())
        } else {
            Err(ApiError::CannotHaveZeroAdmin)
        }
    })
    .await
}

/// Deletes a user with all plays, imports and uploaded files.
#[server(input = Json)]
pub async fn delete_account(user_id: Uuid) -> Answer<()> {
    answer(async |call| {
        call.admin().await?;
        let files = import::files_of(&call.state, user_id).await?;
        let mut conn = call.state.db.acquire().await?;
        if !users::delete(&mut conn, user_id).await? {
            return Err(ApiError::NotFound);
        }
        import::delete_files(&call.state, &files);
        Ok(())
    })
    .await
}

/// Moves the history of one account into another and deletes the first. For
/// people who have two, for example because Spotify changed their user id.
#[server(input = Json)]
pub async fn merge_accounts(from: Uuid, into: Uuid) -> Answer<()> {
    answer(async |call| {
        let admin = call.admin().await?;
        // Their own account has to stay, and with it an admin.
        if from == into || from == admin.id {
            return Err(ApiError::Malformed);
        }
        let files = import::files_of(&call.state, from).await?;
        let mut conn = call.state.db.acquire().await?;
        match users::merge(&mut conn, from, into).await? {
            Merge::Done { moved } => {
                tracing::info!(%from, %into, moved, "accounts merged");
                import::delete_files(&call.state, &files);
                Ok(())
            }
            Merge::NotFound => Err(ApiError::NotFound),
            Merge::ImportRunning => Err(ApiError::AlreadyImporting),
        }
    })
    .await
}

/// Open to everyone, as the login page depends on it.
#[server(input = Json)]
pub async fn preferences() -> Answer<GlobalPreferences> {
    answer(async |call| Ok(instance::preferences(&call.state.db).await?)).await
}

#[server(input = Json)]
pub async fn update_preferences(update: GlobalPreferencesUpdate) -> Answer<GlobalPreferences> {
    answer(async |call| {
        call.admin().await?;
        Ok(instance::update_preferences(&call.state.db, update).await?)
    })
    .await
}

#[server(input = Json)]
pub async fn version() -> Answer<VersionInfo> {
    answer(async |call| {
        Ok(VersionInfo {
            version: VERSION.to_owned(),
            update_available: call.state.github.has_newer_release().await,
        })
    })
    .await
}
