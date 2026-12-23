//! Loads what a page starts with, before the page is drawn. That way pages
//! know at once who is asking, and send strangers to the login.

use axum::{
    extract::{MatchedPath, Query, Request, State},
    http::{HeaderMap, StatusCode, Uri},
    middleware::Next,
    response::{IntoResponse, Response},
};

use super::{
    auth,
    db::{instance, users},
    negotiation,
    state::AppState,
    wrapped,
};
use crate::{api::ApiError, state::Snapshot};

/// For the routes of pages, and for the page that says "not found".
pub async fn provide(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    // Other files have no route either, and need no user.
    let is_page = request.extensions().get::<MatchedPath>().is_some()
        || negotiation::accepts_html(request.headers());
    if is_page && let Err(error) = attach(&state, &mut request).await {
        return error;
    }
    next.run(request).await
}

pub async fn attach(state: &AppState, request: &mut Request) -> Result<(), Response> {
    let snapshot = load(state, request.headers(), request.uri())
        .await
        .map_err(|_| {
            let text = "The server had a problem. Try again later.";
            (StatusCode::INTERNAL_SERVER_ERROR, text).into_response()
        })?;
    request.extensions_mut().insert(snapshot);
    Ok(())
}

async fn load(state: &AppState, headers: &HeaderMap, uri: &Uri) -> Result<Snapshot, ApiError> {
    let query = Query::<Vec<(String, String)>>::try_from_uri(uri).unwrap_or_default();
    let field = |name: &str| {
        let (_, value) = query.iter().find(|(key, _)| key == name)?;
        Some(value.clone())
    };
    let db = &state.db;
    // A token that no longer works does not make its visitor a guest.
    let token = field("token").filter(|token| !token.is_empty());
    let owner = match &token {
        Some(token) => users::id_by_public_token(db, token).await?,
        None => None,
    };
    let (user, token) = match owner {
        Some(owner) => (users::get(db, owner).await?, token),
        None => (auth::session_user(state, headers).await?, None),
    };
    let accounts = match user {
        Some(_) => users::accounts(db).await?,
        None => Vec::new(),
    };
    let wrapped_year = match &user {
        Some(user) => wrapped::year_shown(db, user, &state.config.timezone).await?,
        None => None,
    };
    Ok(Snapshot {
        user,
        token,
        accounts,
        preferences: instance::preferences(db).await?,
        wrapped_year,
        ..Snapshot::default()
    }
    .with_interval_of(field))
}
