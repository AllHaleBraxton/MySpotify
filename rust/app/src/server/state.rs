//! What every request and background job shares.

use std::{ops::Deref, sync::Arc};

use axum::extract::FromRef;
use leptos::config::LeptosOptions;
use sqlx::PgPool;

use super::{
    config::Config,
    db::instance,
    github::Github,
    metrics::Metrics,
    secret::Secret,
    session::Sessions,
    spotify::{Addresses, Spotify},
};

/// Kept on the server: it holds the database connection and the signing key.
#[derive(Clone)]
pub struct AppState(Arc<Inner>);

pub struct Inner {
    pub config: Config,
    pub leptos: LeptosOptions,
    pub db: PgPool,
    pub sessions: Sessions,
    pub spotify: Spotify,
    pub github: Github,
    pub metrics: Metrics,
}

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("cannot read the signing key: {0}")]
    Database(#[from] sqlx::Error),
    #[error("cannot use the signing key: {0}")]
    Session(#[from] jsonwebtoken::errors::Error),
    #[error("cannot set up requests to Spotify: {0}")]
    Spotify(#[from] super::spotify::SpotifyError),
    #[error("cannot set up metrics: {0}")]
    Metrics(#[from] prometheus::Error),
}

impl AppState {
    pub async fn new(
        config: Config,
        leptos: LeptosOptions,
        db: PgPool,
        spotify: Addresses,
    ) -> Result<Self, StateError> {
        let key = Secret::new(instance::jwt_key(&db, Secret::random().expose()).await?);
        Ok(Self(Arc::new(Inner {
            sessions: Sessions::new(&key, config.session_validity)?,
            spotify: Spotify::new(&config, spotify)?,
            github: Github::default(),
            metrics: Metrics::new()?,
            config,
            leptos,
            db,
        })))
    }
}

impl Deref for AppState {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl FromRef<AppState> for LeptosOptions {
    fn from_ref(state: &AppState) -> Self {
        state.leptos.clone()
    }
}
