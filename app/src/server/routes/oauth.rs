//! Login through Spotify.

use axum::{
    Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use axum_extra::extract::{CookieJar, cookie::Cookie};
use subtle::ConstantTimeEq;

use super::params::Params;
use crate::{
    api::ApiError,
    server::{
        auth::{cookie, expired_cookie, new_session},
        db::{instance, users},
        secret::Secret,
        spotify::SpotifyError,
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
        let cookies = cookies.add(new_session(&state, user_id).await?);
        return Ok((StatusCode::NO_CONTENT, cookies).into_response());
    }
    let expected = Secret::random();
    let url = state.spotify.login_url(&expected)?;
    let cookies = cookies.add(cookie(&state, STATE_COOKIE, expected.expose().to_owned()));
    Ok((cookies, Redirect::to(url.as_str())).into_response())
}

#[derive(Debug, thiserror::Error)]
enum LoginError {
    #[error(transparent)]
    Spotify(#[from] SpotifyError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Session(#[from] ApiError),
    #[error("it was not completed at Spotify")]
    Incomplete,
    #[error("it came back to another browser than it started in, or twice")]
    StartedElsewhere,
}

/// Always ends in the app. If the login failed, it shows the login page again.
async fn return_from_spotify(
    State(state): State<AppState>,
    params: Params,
    cookies: CookieJar,
) -> Response {
    let login = match (params.get("code"), params.get("state")) {
        (Some(code), Some(given)) if started_here(&cookies, given) => {
            login(&state, &Secret::new(code)).await
        }
        (Some(_), Some(_)) => Err(LoginError::StartedElsewhere),
        // For example because the user pressed "Cancel"
        _ => Err(LoginError::Incomplete),
    };

    let cookies = cookies.add(expired_cookie(STATE_COOKIE));
    let (cookies, path) = match login {
        Ok(Some(session)) => (cookies.add(session), "/".to_owned()),
        Ok(None) => (cookies, "/registrations-disabled".to_owned()),
        Err(error) => {
            let path = failure_page(&error);
            tracing::warn!(%error, "a login failed");
            (cookies, path)
        }
    };
    let target = format!("{}{path}", state.config.public_url);
    (cookies, Redirect::to(&target)).into_response()
}

/// The login page, which tells what happened.
fn failure_page(error: &LoginError) -> String {
    match error {
        LoginError::Spotify(SpotifyError::RateLimited { wait, .. }) => {
            format!("/login?failed=true&wait={}", wait.as_secs().div_ceil(60))
        }
        _ => "/login?failed=true".to_owned(),
    }
}

fn started_here(cookies: &CookieJar, given_state: &str) -> bool {
    cookies.get(STATE_COOKIE).is_some_and(|expected| {
        expected
            .value()
            .as_bytes()
            .ct_eq(given_state.as_bytes())
            .into()
    })
}

/// `None` when the user is new and registrations are off.
async fn login(state: &AppState, code: &Secret) -> Result<Option<Cookie<'static>>, LoginError> {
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
    Ok(Some(new_session(state, user_id).await?))
}
