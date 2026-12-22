//! What server functions need from the request they answer.

use axum::http::{HeaderMap, HeaderValue, header::SET_COOKIE, request::Parts};
use axum_extra::extract::cookie::Cookie;
use leptos::context::use_context;
use leptos_axum::ResponseOptions;
use shared::user::User;

use super::{auth, state::AppState};
use crate::api::ApiError;

/// Server functions answer under this path. A page that is rendered on the
/// server calls them directly, under its own path.
const PREFIX: &str = "/api/";

pub struct Call {
    pub state: AppState,
    headers: HeaderMap,
    response: ResponseOptions,
}

impl Call {
    fn current() -> Option<(Self, bool)> {
        let parts = use_context::<Parts>()?;
        let from_browser = parts.uri.path().starts_with(PREFIX);
        let call = Self {
            state: use_context()?,
            headers: parts.headers,
            response: use_context()?,
        };
        Some((call, from_browser))
    }

    pub async fn session(&self) -> Result<Option<User>, ApiError> {
        auth::session_user(&self.state, &self.headers).await
    }

    pub async fn user(&self) -> Result<User, ApiError> {
        auth::require_session(&self.state, &self.headers).await
    }

    pub async fn admin(&self) -> Result<User, ApiError> {
        auth::require_admin(&self.state, &self.headers).await
    }

    /// The owner of a public link, or else the user who is logged in.
    pub async fn guest(&self, token: Option<String>) -> Result<User, ApiError> {
        auth::guest_user(&self.state, &self.headers, token.as_deref())
            .await?
            .ok_or(ApiError::NotLogged)
    }

    pub fn set_cookie(&self, cookie: &Cookie<'_>) -> Result<(), ApiError> {
        let value = HeaderValue::from_str(&cookie.to_string()).map_err(|_| ApiError::Internal)?;
        self.response.append_header(SET_COOKIE, value);
        Ok(())
    }
}

/// Runs the body of a server function. Errors get their HTTP status, unless
/// they happen inside a page, which then shows them itself.
pub async fn answer<T>(
    work: impl AsyncFnOnce(&Call) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let Some((call, from_browser)) = Call::current() else {
        tracing::error!("a server function was called outside of a request");
        return Err(ApiError::Internal);
    };
    let result = work(&call).await;
    if let Err(error) = &result
        && from_browser
    {
        call.response.set_status(error.status());
    }
    result
}
