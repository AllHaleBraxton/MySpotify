//! `GET /health`, for Docker and monitoring. It needs no login and says only
//! whether the app can work.

use std::time::Duration;

use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use serde_json::{Value, json};

use crate::server::{github::VERSION, state::AppState};

/// Shorter than the time that callers usually wait.
const PATIENCE: Duration = Duration::from_secs(3);

pub fn router() -> Router<AppState> {
    Router::new().route("/health", get(health))
}

async fn health(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    let query = sqlx::query("SELECT 1").execute(&state.db);
    let database_answers = matches!(tokio::time::timeout(PATIENCE, query).await, Ok(Ok(_)));
    let (code, status) = if database_answers {
        (StatusCode::OK, "ok")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
    };
    (code, Json(json!({ "status": status, "version": VERSION })))
}
