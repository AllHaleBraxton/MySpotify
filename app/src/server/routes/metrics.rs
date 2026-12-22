//! `GET /metrics` for Prometheus.

use axum::{
    Router,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use axum_extra::{
    TypedHeader,
    headers::{Authorization, authorization::Basic},
};
use subtle::ConstantTimeEq;

use crate::server::{config::Credentials, state::AppState};

pub fn router() -> Router<AppState> {
    Router::new().route("/metrics", get(metrics))
}

async fn metrics(
    State(state): State<AppState>,
    login: Option<TypedHeader<Authorization<Basic>>>,
) -> Response {
    let allowed = match (&state.config.prometheus, &login) {
        (Some(expected), Some(TypedHeader(given))) => matches(expected, given),
        // Not configured means closed, not open.
        _ => false,
    };
    if !allowed {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Basic")],
        )
            .into_response();
    }
    match state.metrics.text() {
        Ok(text) => ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], text).into_response(),
        Err(error) => {
            tracing::error!(%error, "cannot write metrics");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Always compares both values, so that the time taken tells nothing.
fn matches(expected: &Credentials, given: &Authorization<Basic>) -> bool {
    let equal = |expected: &str, given: &str| expected.as_bytes().ct_eq(given.as_bytes());
    let username = equal(expected.username.expose(), given.username());
    let password = equal(expected.password.expose(), given.password());
    (username & password).into()
}
