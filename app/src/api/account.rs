//! The user's own account.

use leptos::{prelude::*, server_fn::codec::Json};
use shared::{
    pages::SpotifyProfile,
    user::{SettingsUpdate, User},
};

use super::{Answer, PublicToken};
#[cfg(feature = "ssr")]
use {
    super::ApiError,
    crate::server::{
        auth::{SESSION_COOKIE, expired_cookie},
        call::answer,
        db::{catalog, users},
        secret::Secret,
    },
    shared::user::Rename,
    validator::Validate,
};

/// `None` for visitors who are not logged in and have no public link.
#[server(input = Json)]
pub async fn me(token: PublicToken) -> Answer<Option<User>> {
    answer(async |call| match call.guest(token).await {
        Ok(user) => Ok(Some(user)),
        Err(ApiError::NotLogged) => Ok(None),
        Err(error) => Err(error),
    })
    .await
}

#[server(input = Json)]
pub async fn log_out() -> Answer<()> {
    answer(async |call| call.set_cookie(&expired_cookie(SESSION_COOKIE))).await
}

/// Ends all sessions of the user, on every device.
#[server(input = Json)]
pub async fn log_out_everywhere() -> Answer<()> {
    answer(async |call| {
        let user = call.user().await?;
        users::end_sessions(&call.state.db, user.id).await?;
        call.set_cookie(&expired_cookie(SESSION_COOKIE))
    })
    .await
}

#[server(input = Json)]
pub async fn update_settings(update: SettingsUpdate) -> Answer<()> {
    answer(async |call| {
        let user = call.user().await?;
        let db = &call.state.db;
        update.validate().map_err(|_| ApiError::Malformed)?;
        // PostgreSQL would refuse every later query with an unknown time zone.
        if let Some(Some(timezone)) = &update.timezone
            && !users::timezone_exists(db, timezone).await?
        {
            return Err(ApiError::Malformed);
        }
        Ok(users::update_settings(db, user.id, &update).await?)
    })
    .await
}

#[server(input = Json)]
pub async fn change_username(new_name: String) -> Answer<()> {
    answer(async |call| {
        let user = call.user().await?;
        let rename = Rename { new_name };
        rename.validate().map_err(|_| ApiError::Malformed)?;
        Ok(users::rename(&call.state.db, user.id, &rename.new_name).await?)
    })
    .await
}

/// Makes a public link. A link made before stops working.
#[server(input = Json)]
pub async fn generate_public_token() -> Answer<String> {
    answer(async |call| {
        let user = call.user().await?;
        let token = Secret::random();
        users::set_public_token(&call.state.db, user.id, Some(token.expose())).await?;
        Ok(token.expose().to_owned())
    })
    .await
}

#[server(input = Json)]
pub async fn delete_public_token() -> Answer<()> {
    answer(async |call| {
        let user = call.user().await?;
        Ok(users::set_public_token(&call.state.db, user.id, None).await?)
    })
    .await
}

/// Hides an artist from all statistics.
#[server(input = Json)]
pub async fn blacklist_artist(artist_id: String) -> Answer<()> {
    answer(async |call| {
        let user = call.user().await?;
        let known = catalog::artists(&call.state.db, std::slice::from_ref(&artist_id)).await?;
        if known.is_empty() {
            return Err(ApiError::NotFound);
        }
        let mut conn = call.state.db.acquire().await?;
        Ok(users::blacklist_artist(&mut conn, user.id, &artist_id).await?)
    })
    .await
}

#[server(input = Json)]
pub async fn unblacklist_artist(artist_id: String) -> Answer<()> {
    answer(async |call| {
        let user = call.user().await?;
        let mut conn = call.state.db.acquire().await?;
        Ok(users::unblacklist_artist(&mut conn, user.id, &artist_id).await?)
    })
    .await
}

/// The Spotify account behind the user, asked from Spotify.
#[server(input = Json)]
pub async fn spotify_account() -> Answer<SpotifyProfile> {
    answer(async |call| {
        let user = call.user().await?;
        let client = call.state.spotify.as_user(&call.state.db, user.id);
        let profile = client.profile().await?;
        Ok(SpotifyProfile {
            id: profile.id,
            display_name: profile.display_name,
        })
    })
    .await
}
