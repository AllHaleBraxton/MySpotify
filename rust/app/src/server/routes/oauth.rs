//! Login through Spotify.

use axum::{
    Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use axum_extra::extract::CookieJar;
use subtle::ConstantTimeEq;

use super::params::Params;
use crate::{
    api::ApiError,
    server::{
        auth::{cookie, expired_cookie, session_cookie},
        db::{instance, users},
        secret::Secret,
        state::AppState,
    },
};

/// Holds the state between leaving for Spotify and coming back.
const STATE_COOKIE: &str = "oauth";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/oauth/spotify", get(leave_for_spotify))
        .route("/oauth/spotify/callback", get(return_from_spotify))
}

async fn leave_for_spotify(
    State(state): State<AppState>,
    cookies: CookieJar,
) -> Result<Response, ApiError> {
    if let Some(user_id) = state.config.offline_user {
        let session = state.sessions.issue(user_id).map_err(cannot_sign)?;
        let cookies = cookies.add(session_cookie(&state, &session));
        return Ok((StatusCode::NO_CONTENT, cookies).into_response());
    }
    let expected = Secret::random();
    let url = state.spotify.login_url(&expected)?;
    let cookies = cookies.add(cookie(&state, STATE_COOKIE, expected.expose().to_owned()));
    Ok((cookies, Redirect::to(url.as_str())).into_response())
}

/// Always ends in the app. If the login failed, it shows the login page again.
async fn return_from_spotify(
    State(state): State<AppState>,
    params: Params,
    cookies: CookieJar,
) -> Result<Response, ApiError> {
    let (Some(code), Some(given_state)) = (params.get("code"), params.get("state")) else {
        return Err(ApiError::Malformed);
    };
    let expected = cookies.get(STATE_COOKIE).map(|cookie| cookie.value());
    let same_browser =
        expected.is_some_and(|expected| expected.as_bytes().ct_eq(given_state.as_bytes()).into());
    let login = if same_browser {
        login(&state, &Secret::new(code)).await
    } else {
        tracing::warn!("a login came back to another browser than it started in, or twice");
        Err(ApiError::Malformed)
    };

    let cookies = cookies.add(expired_cookie(STATE_COOKIE));
    let (cookies, path) = match login {
        Ok(Some(session)) => (cookies.add(session_cookie(&state, &session)), "/"),
        Ok(None) => (cookies, "/registrations-disabled"),
        Err(_) => (cookies, "/"),
    };
    let target = format!("{}{path}", state.config.public_url);
    Ok((cookies, Redirect::to(&target)).into_response())
}

/// `None` when the user is new and registrations are off.
async fn login(state: &AppState, code: &Secret) -> Result<Option<Secret>, ApiError> {
    let tokens = state.spotify.exchange_code(code).await?;
    let profile = state.spotify.profile(&tokens.access).await?;
    let user_id = match users::id_by_spotify_id(&state.db, &profile.id).await? {
        Some(id) => id,
        None if instance::preferences(&state.db).await?.allow_registrations => {
            let name = profile.display_name.as_deref().unwrap_or(&profile.id);
            users::create(&state.db, name, &profile.id).await?
        }
        None => return Ok(None),
    };
    users::set_tokens(
        &state.db,
        user_id,
        tokens.access.expose(),
        tokens.refresh.as_ref().map(Secret::expose),
        tokens.expires_at,
    )
    .await?;
    state.sessions.issue(user_id).map(Some).map_err(cannot_sign)
}

fn cannot_sign(error: jsonwebtoken::errors::Error) -> ApiError {
    tracing::error!(%error, "cannot sign a session");
    ApiError::Internal
}
