//! A stand-in for Spotify. It invents every item it is asked for: the track
//! `foo2track1` is on the album `foo2album` by the artist `foo2artist`.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use app::server::spotify::Addresses;
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::TestResult;

#[derive(Debug, Clone)]
pub struct Request {
    /// Such as `GET /v1/me`.
    pub route: String,
    pub query: String,
    pub authorization: String,
    pub body: String,
}

pub struct Answer {
    pub status: u16,
    pub retry_after: Option<&'static str>,
    pub body: Value,
}

impl Answer {
    pub fn new(status: u16, body: Value) -> Self {
        Self {
            status,
            retry_after: None,
            body,
        }
    }
}

#[derive(Default)]
struct Records {
    requests: Vec<Request>,
    /// Answers to give before the usual ones, by route.
    planned: HashMap<String, VecDeque<Answer>>,
    tokens: u32,
}

#[derive(Clone)]
pub struct FakeSpotify {
    records: Arc<Mutex<Records>>,
    url: String,
}

impl FakeSpotify {
    pub async fn start() -> TestResult<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let spotify = Self {
            records: Arc::default(),
            url: format!("http://{}", listener.local_addr()?),
        };
        let router = Router::new().fallback(answer).with_state(spotify.clone());
        tokio::spawn(async move { axum::serve(listener, router).await });
        Ok(spotify)
    }

    pub fn addresses(&self) -> Addresses {
        Addresses {
            accounts: self.url.clone(),
            api: format!("{}/v1", self.url),
        }
    }

    fn records(&self) -> MutexGuard<'_, Records> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives this answer once to the next request of a route.
    pub fn plan(&self, route: &str, answer: Answer) {
        let mut records = self.records();
        let planned = records.planned.entry(route.to_owned()).or_default();
        planned.push_back(answer);
    }

    pub fn requests(&self, route: &str) -> Vec<Request> {
        let mut requests = self.records().requests.clone();
        requests.retain(|request| request.route == route);
        requests
    }

    pub fn routes(&self) -> Vec<String> {
        let records = self.records();
        records.requests.iter().map(|r| r.route.clone()).collect()
    }
}

async fn answer(
    State(spotify): State<FakeSpotify>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let route = format!("{method} {}", uri.path());
    let query = uri.query().unwrap_or_default().to_owned();
    let mut records = spotify.records();
    let authorization = headers.get(header::AUTHORIZATION);
    records.requests.push(Request {
        route: route.clone(),
        query: query.clone(),
        authorization: authorization
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned(),
        body: String::from_utf8_lossy(&body).into_owned(),
    });
    if let Some(planned) = records
        .planned
        .get_mut(&route)
        .and_then(VecDeque::pop_front)
    {
        let status = StatusCode::from_u16(planned.status).unwrap_or_default();
        let mut response = (status, Json(planned.body)).into_response();
        if let Some(value) = planned.retry_after.and_then(|text| text.parse().ok()) {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
        return response;
    }

    let id = uri.path().rsplit('/').next().unwrap_or_default();
    match route.as_str() {
        "POST /api/token" => {
            records.tokens += 1;
            Json(json!({
                "access_token": format!("secret-access-{}", records.tokens),
                "refresh_token": format!("secret-refresh-{}", records.tokens),
                "expires_in": 3600,
            }))
            .into_response()
        }
        "GET /v1/me" => Json(json!({ "id": "spotify-ann", "display_name": "Ann" })).into_response(),
        "GET /v1/me/player/recently-played" => {
            Json(json!({ "items": [], "next": null })).into_response()
        }
        "GET /v1/search" => {
            let items = [track("foundtrack1")];
            Json(json!({ "tracks": { "items": items, "next": null } })).into_response()
        }
        "PUT /v1/me/player/play" => StatusCode::NO_CONTENT.into_response(),
        "POST /v1/me/playlists" => Json(json!({ "id": "newplaylist" })).into_response(),
        "GET /v1/me/playlists" if query.contains("offset") => {
            Json(json!({ "items": [playlist("p3", "spotify-ann")], "next": null })).into_response()
        }
        "GET /v1/me/playlists" => {
            let next = format!("{}/v1/me/playlists?offset=2", spotify.url);
            let items = [playlist("p1", "spotify-ann"), playlist("p2", "someone")];
            Json(json!({ "items": items, "next": next })).into_response()
        }
        route if route.starts_with("POST /v1/playlists/") && route.ends_with("/items") => {
            (StatusCode::CREATED, Json(json!({ "snapshot_id": "s" }))).into_response()
        }
        route if route.starts_with("GET /v1/tracks/") => Json(track(id)).into_response(),
        route if route.starts_with("GET /v1/albums/") => Json(album(id)).into_response(),
        route if route.starts_with("GET /v1/artists/") => Json(artist(id)).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn playlist(id: &str, owner: &str) -> Value {
    json!({ "id": id, "name": id, "images": null, "owner": { "id": owner } })
}

/// Like Spotify since 2026, without `popularity` and other removed fields.
pub fn track(id: &str) -> Value {
    let name = id.split("track").next().unwrap_or_default();
    json!({
        "id": id,
        "name": format!("Name of {id}"),
        "album": { "id": format!("{name}album"), "name": "Album" },
        "artists": [{ "id": format!("{name}artist"), "name": "Artist" }],
        "disc_number": 1,
        "track_number": 1,
        "duration_ms": 200_000,
        "explicit": false,
        "is_local": false,
        "external_urls": { "spotify": "https://open.test" },
        "href": "",
        "type": "track",
        "uri": format!("spotify:track:{id}"),
    })
}

fn album(id: &str) -> Value {
    let name = id.split("album").next().unwrap_or_default();
    json!({
        "id": id,
        "name": format!("Name of {id}"),
        "album_type": "album",
        "artists": [{ "id": format!("{name}artist"), "name": "Artist" }],
        "images": [{ "url": "https://i.scdn.co/image/1", "width": 64, "height": 64 }],
        "release_date": "2001",
        "release_date_precision": "year",
        "uri": format!("spotify:album:{id}"),
    })
}

fn artist(id: &str) -> Value {
    json!({ "id": id, "name": format!("Name of {id}"), "uri": format!("spotify:artist:{id}") })
}
