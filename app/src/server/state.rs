//! What every request and background job shares.

use std::{
    ops::Deref,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

use axum::extract::FromRef;
use chrono::Utc;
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
    /// When to fetch what a pause of Spotify held up, in Unix time. 0 when
    /// nothing is missing.
    fetch_again_at: AtomicI64,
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
            fetch_again_at: AtomicI64::new(0),
            config,
            leptos,
            db,
        })))
    }

    /// Some albums or artists could not be fetched before the end of a pause.
    /// `None` when all are stored.
    pub fn fetch_again_after(&self, pause: Option<Duration>) {
        let at = pause.map_or(0, |pause| {
            let seconds = i64::try_from(pause.as_secs()).unwrap_or(i64::MAX);
            Utc::now().timestamp().saturating_add(seconds)
        });
        self.fetch_again_at.store(at, Ordering::Relaxed);
    }

    pub fn must_fetch_again(&self) -> bool {
        let at = self.fetch_again_at.load(Ordering::Relaxed);
        at != 0 && at <= Utc::now().timestamp()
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
