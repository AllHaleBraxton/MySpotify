//! Who is asking, and whether they may.

use axum::{
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, header},
    middleware::Next,
    response::Response,
};
use axum_extra::extract::{
    CookieJar,
    cookie::{Cookie, SameSite},
};
use shared::user::User;
use uuid::Uuid;

use super::{
    db::{instance, users},
    session::{NewSession, Session},
    state::AppState,
};
use crate::api::ApiError;

pub const SESSION_COOKIE: &str = "token";

/// The user who is logged in.
pub async fn session_user(state: &AppState, headers: &HeaderMap) -> Result<Option<User>, ApiError> {
    let Some(session) = session(state, headers) else {
        return Ok(None);
    };
    if !is_current(state, &session).await? {
        return Ok(None);
    }
    Ok(users::get(&state.db, session.user_id).await?)
}

fn session(state: &AppState, headers: &HeaderMap) -> Option<Session> {
    let cookies = CookieJar::from_headers(headers);
    state.sessions.read(cookies.get(SESSION_COOKIE)?.value())
}

/// Whether the user still exists and has not ended all sessions since.
async fn is_current(state: &AppState, session: &Session) -> Result<bool, ApiError> {
    let version = users::session_version(&state.db, session.user_id).await?;
    Ok(version == Some(session.version))
}

/// Logs a user in.
pub async fn new_session(state: &AppState, user_id: Uuid) -> Result<Cookie<'static>, ApiError> {
    let version = users::session_version(&state.db, user_id).await?;
    let session = state
        .sessions
        .issue(user_id, version.unwrap_or_default())
        .map_err(cannot_sign)?;
    Ok(session_cookie(state, &session))
}

fn cannot_sign(error: jsonwebtoken::errors::Error) -> ApiError {
    tracing::error!(%error, "cannot sign a session");
    ApiError::Internal
}

/// Gives people who use the app a later end of their session.
pub async fn keep_logged_in(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let session = session(&state, request.headers());
    let from_app = request.uri().path().starts_with("/api/");
    let mut response = next.run(request).await;
    // Other files may be stored on the way, where no cookie may be.
    if let Some(session) = session
        && (from_app || is_page(&response))
        && !changes_session(&response)
        && let Some(cookie) = renewed(&state, &session).await
        && let Ok(cookie) = HeaderValue::from_str(&cookie.to_string())
    {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

async fn renewed(state: &AppState, session: &Session) -> Option<Cookie<'static>> {
    let renewed = state.sessions.renew(session)?.map_err(cannot_sign).ok()?;
    let is_current = is_current(state, session).await.unwrap_or(false);
    is_current.then(|| session_cookie(state, &renewed))
}

pub fn is_page(response: &Response) -> bool {
    let kind = response.headers().get(header::CONTENT_TYPE);
    kind.is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"))
}

/// Such as when logging out.
fn changes_session(response: &Response) -> bool {
    let start = format!("{SESSION_COOKIE}=");
    let cookies = response.headers().get_all(header::SET_COOKIE);
    cookies
        .iter()
        .any(|cookie| cookie.as_bytes().starts_with(start.as_bytes()))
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
/// Browsers keep it when they are closed.
fn session_cookie(state: &AppState, session: &NewSession) -> Cookie<'static> {
    let cookie = cookie(state, SESSION_COOKIE, session.token.expose().to_owned());
    Cookie::build(cookie)
        .max_age(session.valid_for.try_into().unwrap_or_default())
        .build()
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
