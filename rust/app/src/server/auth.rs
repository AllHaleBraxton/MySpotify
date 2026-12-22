//! Who is asking, and whether they may.

use axum::http::HeaderMap;
use axum_extra::extract::{
    CookieJar,
    cookie::{Cookie, SameSite},
};
use shared::user::User;

use super::{
    db::{instance, users},
    secret::Secret,
    state::AppState,
};
use crate::api::ApiError;

pub const SESSION_COOKIE: &str = "token";

/// The user who is logged in.
pub async fn session_user(state: &AppState, headers: &HeaderMap) -> Result<Option<User>, ApiError> {
    let cookies = CookieJar::from_headers(headers);
    let Some(id) = cookies
        .get(SESSION_COOKIE)
        .and_then(|cookie| state.sessions.user_id(cookie.value()))
    else {
        return Ok(None);
    };
    Ok(users::get(&state.db, id).await?)
}

/// The user whose public link is used, or else the one who is logged in.
pub async fn guest_user(
    state: &AppState,
    headers: &HeaderMap,
    public_token: Option<&str>,
) -> Result<Option<User>, ApiError> {
    if let Some(token) = public_token.filter(|token| !token.is_empty())
        && let Some(id) = users::id_by_public_token(&state.db, token).await?
    {
        return Ok(users::get(&state.db, id).await?);
    }
    session_user(state, headers).await
}

pub async fn require_session(state: &AppState, headers: &HeaderMap) -> Result<User, ApiError> {
    session_user(state, headers)
        .await?
        .ok_or(ApiError::NotLogged)
}

pub async fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<User, ApiError> {
    let user = require_session(state, headers).await?;
    if user.admin {
        Ok(user)
    } else {
        Err(ApiError::NotAdmin)
    }
}

pub async fn require_affinity(state: &AppState) -> Result<(), ApiError> {
    if instance::preferences(&state.db).await?.allow_affinity {
        Ok(())
    } else {
        Err(ApiError::AffinityNotAllowed)
    }
}

/// `Lax` instead of the original's `Strict`: pages are now rendered on the
/// server, and browsers leave out `Strict` cookies when a visitor arrives from
/// another site, such as from Spotify's login. `Lax` still leaves them out of
/// requests that other sites make with POST, and every change is a POST.
pub fn session_cookie(state: &AppState, token: &Secret) -> Cookie<'static> {
    cookie(state, SESSION_COOKIE, token.expose().to_owned())
}

/// Hidden from scripts, and sent only over HTTPS if the app uses it.
pub fn cookie(state: &AppState, name: &'static str, value: String) -> Cookie<'static> {
    Cookie::build((name, value))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(state.config.is_https())
        .build()
}

/// Makes the browser forget a cookie.
pub fn expired_cookie(name: &'static str) -> Cookie<'static> {
    let mut cookie = Cookie::build((name, "")).path("/").http_only(true).build();
    cookie.make_removal();
    cookie
}
