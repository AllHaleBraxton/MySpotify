//! Prometheus metrics, with the original's names.

use std::time::Instant;

use axum::{
    extract::{MatchedPath, Request, State},
    http::Method,
    middleware::Next,
    response::Response,
};
use prometheus::{IntCounterVec, IntGaugeVec, Opts, Registry, TextEncoder};
use shared::import::ImportKind;
use uuid::Uuid;

use super::state::AppState;

pub struct Metrics {
    registry: Registry,
    http_requests: IntCounterVec,
    http_duration: IntGaugeVec,
    imports: IntCounterVec,
    tracks: IntCounterVec,
    albums: IntCounterVec,
    artists: IntCounterVec,
}

impl Metrics {
    pub fn new() -> prometheus::Result<Self> {
        let registry = Registry::new();
        let counter = |name: &str, help: &str, labels: &[&str]| {
            let counter = IntCounterVec::new(Opts::new(name, help), labels)?;
            registry.register(Box::new(counter.clone()))?;
            prometheus::Result::Ok(counter)
        };
        let http = ["method", "endpoint", "status"];
        let http_duration = IntGaugeVec::new(
            Opts::new(
                "http_request_duration_nanoseconds",
                "Duration of HTTP requests in nanoseconds",
            ),
            &http,
        )?;
        registry.register(Box::new(http_duration.clone()))?;
        let ingested = |kind: &str| {
            counter(
                &format!("ingested_{kind}_total"),
                &format!("Total number of ingested {kind} from Spotify API"),
                &["user"],
            )
        };
        Ok(Self {
            http_requests: counter(
                "http_requests_total",
                "Total number of HTTP requests",
                &http,
            )?,
            http_duration,
            imports: counter(
                "imports_total",
                "Total number of imports",
                &["type", "user", "status"],
            )?,
            tracks: ingested("tracks")?,
            albums: ingested("albums")?,
            artists: ingested("artists")?,
            registry,
        })
    }

    pub fn import_finished(&self, kind: ImportKind, user_id: Uuid, success: bool) {
        let status = if success { "success" } else { "failure" };
        self.imports
            .with_label_values(&[kind.as_str(), &user_id.to_string(), status])
            .inc();
    }

    pub fn ingested_tracks(&self, user_id: Uuid, count: usize) {
        add(&self.tracks, user_id, count);
    }

    pub fn ingested_albums(&self, user_id: Uuid, count: usize) {
        add(&self.albums, user_id, count);
    }

    pub fn ingested_artists(&self, user_id: Uuid, count: usize) {
        add(&self.artists, user_id, count);
    }

    /// In the text format that Prometheus reads.
    pub fn text(&self) -> prometheus::Result<String> {
        TextEncoder::new().encode_to_string(&self.registry.gather())
    }
}

fn add(counter: &IntCounterVec, user_id: Uuid, count: usize) {
    if count > 0 {
        counter
            .with_label_values(&[&user_id.to_string()])
            .inc_by(count as u64);
    }
}

/// Counts requests by route, such as `/artist/{id}/stats`. The number of series
/// stays small, whatever addresses and methods visitors try.
pub async fn measure(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let method = match *request.method() {
        Method::GET => "GET",
        Method::POST => "POST",
        Method::PATCH => "PATCH",
        Method::PUT => "PUT",
        Method::DELETE => "DELETE",
        _ => return next.run(request).await,
    };
    let route = request.extensions().get::<MatchedPath>().cloned();
    let start = Instant::now();
    let response = next.run(request).await;

    let status = response.status();
    let route = route.as_ref().map_or("other", MatchedPath::as_str);
    let labels = [method, route, status.as_str()];
    let nanoseconds = i64::try_from(start.elapsed().as_nanos()).unwrap_or(i64::MAX);
    state
        .metrics
        .http_duration
        .with_label_values(&labels)
        .set(nanoseconds);
    state.metrics.http_requests.with_label_values(&labels).inc();
    response
}
