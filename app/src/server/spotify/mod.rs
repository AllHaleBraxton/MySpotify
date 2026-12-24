//! Spotify login and Web API.

use std::{sync::Arc, time::Duration};

use chrono::{DateTime, Utc};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, Url};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use shared::catalog::{Album, Artist, Track};
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use super::{
    config::Config,
    db::users::{self, Tokens},
    secret::Secret,
};

pub mod ingest;
pub mod models;
pub mod queue;

use models::{
    AlbumObject, ArtistObject, Created, Page, PlayedTrack, PlaylistObject, Profile, SearchResult,
    TrackObject,
};
use queue::{Kind, Priority, Queue};

const SCOPES: &str = "user-read-private user-read-email user-read-recently-played \
                      user-modify-playback-state playlist-modify-private playlist-modify-public";
const TIMEOUT: Duration = Duration::from_secs(30);
/// Tokens that end sooner than this are replaced before use.
const MIN_TOKEN_LIFE: chrono::Duration = chrono::Duration::minutes(2);
const PLAYLIST_BATCH: usize = 100;
const MAX_SEARCH_CHARS: usize = 100;

/// Messages never contain tokens, and no addresses, as those can hold some.
#[derive(Debug, thiserror::Error)]
pub enum SpotifyError {
    #[error("the user must log in to Spotify again")]
    LoginRequired,
    #[error("Spotify allows no requests of the kind \"{kind}\" for {} s", wait.as_secs())]
    RateLimited { kind: Kind, wait: Duration },
    #[error("Spotify answered with status {status}: {message}")]
    Refused {
        status: StatusCode,
        message: String,
        /// A code such as `PREMIUM_REQUIRED`, only for requests to a player.
        reason: Option<String>,
    },
    #[error("Spotify cannot be reached: {0}")]
    Unreachable(reqwest::Error),
    #[error("unexpected answer from Spotify: {0}")]
    UnexpectedAnswer(&'static str),
    #[error("not a Spotify id")]
    InvalidId,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

impl From<reqwest::Error> for SpotifyError {
    fn from(error: reqwest::Error) -> Self {
        Self::Unreachable(error.without_url())
    }
}

impl SpotifyError {
    /// Whether the same request can succeed later.
    pub fn is_temporary(&self) -> bool {
        match self {
            Self::Refused { status, .. } => status.is_server_error(),
            Self::RateLimited { .. } | Self::Unreachable(_) => true,
            _ => false,
        }
    }
}

/// Where Spotify is. Tests use their own server.
#[derive(Debug, Clone)]
pub struct Addresses {
    pub accounts: String,
    pub api: String,
}

impl Default for Addresses {
    fn default() -> Self {
        Self {
            accounts: "https://accounts.spotify.com".to_owned(),
            api: "https://api.spotify.com/v1".to_owned(),
        }
    }
}

#[derive(Debug)]
pub struct NewTokens {
    pub access: Secret,
    /// Spotify does not always send a new one.
    pub refresh: Option<Secret>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct Spotify(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    http: Client,
    queue: Queue,
    /// Held while tokens are replaced: a refresh token can work only once.
    refreshing: Mutex<()>,
    addresses: Addresses,
    client_id: String,
    client_secret: Secret,
    redirect_url: String,
}

impl Spotify {
    pub fn new(config: &Config, addresses: Addresses) -> Result<Self, SpotifyError> {
        Ok(Self(Arc::new(Inner {
            http: Client::builder().timeout(TIMEOUT).build()?,
            queue: Queue::default(),
            refreshing: Mutex::new(()),
            addresses,
            client_id: config.spotify_client_id.clone(),
            client_secret: config.spotify_client_secret.clone(),
            redirect_url: format!("{}/oauth/spotify/callback", config.public_url),
        })))
    }

    /// The page on which the user allows access. Spotify sends `state` back.
    pub fn login_url(&self, state: &Secret) -> Result<Url, SpotifyError> {
        Url::parse_with_params(
            &format!("{}/authorize", self.0.addresses.accounts),
            [
                ("client_id", self.0.client_id.as_str()),
                ("response_type", "code"),
                ("redirect_uri", &self.0.redirect_url),
                ("state", state.expose()),
                ("scope", SCOPES),
            ],
        )
        .map_err(|_| SpotifyError::UnexpectedAnswer("invalid login address"))
    }

    pub async fn exchange_code(&self, code: &Secret) -> Result<NewTokens, SpotifyError> {
        self.request_tokens(&[
            ("grant_type", "authorization_code"),
            ("code", code.expose()),
            ("redirect_uri", &self.0.redirect_url),
        ])
        .await
    }

    async fn refresh(&self, refresh_token: &str) -> Result<NewTokens, SpotifyError> {
        self.request_tokens(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ])
        .await
    }

    /// Secrets go into the body and the `Authorization` header, not into the
    /// address as in the original, because addresses end up in logs.
    async fn request_tokens(&self, form: &[(&str, &str)]) -> Result<NewTokens, SpotifyError> {
        #[derive(Deserialize)]
        struct Answer {
            access_token: String,
            refresh_token: Option<String>,
            expires_in: i64,
        }

        let request = self
            .0
            .http
            .post(format!("{}/api/token", self.0.addresses.accounts))
            .basic_auth(&self.0.client_id, Some(self.0.client_secret.expose()))
            .form(form);
        let answer: Answer = read(self.send(Priority::High, "login", request).await?).await?;
        Ok(NewTokens {
            access: Secret::new(answer.access_token),
            refresh: answer.refresh_token.map(Secret::new),
            expires_at: Utc::now() + chrono::Duration::seconds(answer.expires_in.clamp(0, 86_400)),
        })
    }

    /// The Spotify profile that an access token belongs to.
    pub async fn profile(&self, access: &Secret) -> Result<Profile, SpotifyError> {
        let request = self
            .0
            .http
            .get(format!("{}/me", self.0.addresses.api))
            .bearer_auth(access.expose());
        read(self.send(Priority::High, "profile", request).await?).await
    }

    /// Requests with the stored tokens of a user.
    pub fn as_user(&self, db: &PgPool, user_id: Uuid) -> UserClient {
        UserClient {
            spotify: self.clone(),
            db: db.clone(),
            user_id,
        }
    }

    async fn send(
        &self,
        priority: Priority,
        kind: Kind,
        request: RequestBuilder,
    ) -> Result<Response, SpotifyError> {
        let response = self.0.queue.send(priority, kind, request).await?;
        if response.status().is_success() {
            return Ok(response);
        }
        let status = response.status();
        let body: Value = response.json().await.unwrap_or_default();
        Err(SpotifyError::Refused {
            status,
            message: refusal(&body),
            reason: body["error"]["reason"].as_str().map(str::to_owned),
        })
    }

    /// Replaces the user's tokens if they are about to end.
    async fn replace_tokens(&self, db: &PgPool, user_id: Uuid) -> Result<Secret, SpotifyError> {
        let _one_at_a_time = self.0.refreshing.lock().await;
        // Another request may have replaced them while this one waited.
        let tokens = stored_tokens(db, user_id).await?;
        if let Some(access) = usable(&tokens) {
            return Ok(access);
        }
        let old = tokens.refresh_token.ok_or(SpotifyError::LoginRequired)?;
        match self.refresh(&old).await {
            Ok(new) => {
                users::set_tokens(
                    db,
                    user_id,
                    new.access.expose(),
                    new.refresh.as_ref().map(Secret::expose),
                    new.expires_at,
                )
                .await?;
                Ok(new.access)
            }
            // The refresh token ended or was withdrawn. It will never work again.
            Err(SpotifyError::Refused {
                status, message, ..
            }) if status == StatusCode::BAD_REQUEST && message.starts_with("invalid_grant") => {
                tracing::warn!(%user_id, "access to Spotify has ended, the user must log in again");
                users::forget_tokens(db, user_id, &old).await?;
                Err(SpotifyError::LoginRequired)
            }
            Err(error) => Err(error),
        }
    }
}

async fn stored_tokens(db: &PgPool, user_id: Uuid) -> Result<Tokens, SpotifyError> {
    users::tokens(db, user_id)
        .await?
        .ok_or(SpotifyError::LoginRequired)
}

fn usable(tokens: &Tokens) -> Option<Secret> {
    let access = tokens.access_token.as_ref()?;
    (tokens.expires_at - Utc::now() > MIN_TOKEN_LIFE).then(|| Secret::new(access))
}

async fn read<T: DeserializeOwned>(response: Response) -> Result<T, SpotifyError> {
    response.json().await.map_err(|error| {
        // Not the error itself: for tokens it could quote the answer.
        if error.is_decode() {
            SpotifyError::UnexpectedAnswer("it has another format")
        } else {
            error.into()
        }
    })
}

/// `{"error": {"message": …}}` from the API, `{"error": "invalid_grant"}` from
/// the login.
fn refusal(body: &Value) -> String {
    let message = body["error"]["message"]
        .as_str()
        .or_else(|| body["error"].as_str())
        .unwrap_or("no reason given");
    message.chars().take(200).collect()
}

fn kind(path: &str) -> Kind {
    let is = |start| path.starts_with(start);
    if is("/me/player/recently-played") {
        "recently played"
    } else if is("/me/player") {
        "player"
    } else if is("/me/playlists") || is("/playlists") {
        "playlists"
    } else if is("/search") {
        "search"
    } else if is("/tracks") {
        "tracks"
    } else if is("/albums") {
        "albums"
    } else if is("/artists") {
        "artists"
    } else {
        "other"
    }
}

/// Ids become part of addresses, and some come from uploaded files.
pub fn check_id(id: &str) -> Result<&str, SpotifyError> {
    if (1..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        Ok(id)
    } else {
        Err(SpotifyError::InvalidId)
    }
}

#[derive(Debug, Clone)]
pub struct UserClient {
    spotify: Spotify,
    db: PgPool,
    user_id: Uuid,
}

impl UserClient {
    async fn access_token(&self) -> Result<Secret, SpotifyError> {
        if let Some(access) = usable(&stored_tokens(&self.db, self.user_id).await?) {
            return Ok(access);
        }
        // In its own task, so that a visitor who leaves cannot interrupt it
        // between receiving and storing a new refresh token.
        let (spotify, db, user_id) = (self.spotify.clone(), self.db.clone(), self.user_id);
        tokio::spawn(async move { spotify.replace_tokens(&db, user_id).await })
            .await
            .map_err(|_| SpotifyError::UnexpectedAnswer("the refresh was interrupted"))?
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        prepare: impl FnOnce(RequestBuilder) -> RequestBuilder,
    ) -> Result<Response, SpotifyError> {
        let api = &self.spotify.0.addresses.api;
        let url = if path.starts_with('/') {
            format!("{api}{path}")
        } else if path.starts_with(&format!("{api}/")) {
            // The next page, as named by Spotify.
            path.to_owned()
        } else {
            return Err(SpotifyError::UnexpectedAnswer(
                "next page on another server",
            ));
        };
        let kind = kind(url.trim_start_matches(api.as_str()));
        let access = self.access_token().await?;
        let request = self.spotify.0.http.request(method, url);
        let request = prepare(request.bearer_auth(access.expose()));
        self.spotify.send(Priority::Normal, kind, request).await
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, SpotifyError> {
        read(self.request(Method::GET, path, |request| request).await?).await
    }

    /// `None` when Spotify does not know the id.
    async fn find<T: DeserializeOwned>(
        &self,
        kind: &str,
        id: &str,
    ) -> Result<Option<T>, SpotifyError> {
        let Ok(id) = check_id(id) else {
            return Ok(None);
        };
        match self.get(&format!("/{kind}/{id}")).await {
            Ok(found) => Ok(Some(found)),
            Err(SpotifyError::Refused { status, .. })
                if status == StatusCode::NOT_FOUND || status == StatusCode::BAD_REQUEST =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    async fn all_pages<T: DeserializeOwned>(&self, first: &str) -> Result<Vec<T>, SpotifyError> {
        let mut page: Page<T> = self.get(first).await?;
        let mut items = page.items;
        while let Some(next) = page.next {
            page = self.get(&next).await?;
            items.append(&mut page.items);
        }
        Ok(items)
    }

    pub async fn profile(&self) -> Result<Profile, SpotifyError> {
        self.spotify.profile(&self.access_token().await?).await
    }

    pub async fn recently_played(
        &self,
        after: DateTime<Utc>,
    ) -> Result<Vec<PlayedTrack>, SpotifyError> {
        let after = after.timestamp_millis();
        self.all_pages(&format!(
            "/me/player/recently-played?limit=50&after={after}"
        ))
        .await
    }

    pub async fn track(&self, id: &str) -> Result<Option<Track>, SpotifyError> {
        let track: Option<TrackObject> = self.find("tracks", id).await?;
        Ok(track.and_then(TrackObject::into_track))
    }

    pub async fn album(&self, id: &str) -> Result<Option<Album>, SpotifyError> {
        let album: Option<AlbumObject> = self.find("albums", id).await?;
        Ok(album.map(Album::from))
    }

    pub async fn artist(&self, id: &str) -> Result<Option<Artist>, SpotifyError> {
        let artist: Option<ArtistObject> = self.find("artists", id).await?;
        Ok(artist.map(Artist::from))
    }

    /// The best match for a track by an artist.
    pub async fn search(&self, track: &str, artist: &str) -> Result<Option<Track>, SpotifyError> {
        let short = |text: &str| text.chars().take(MAX_SEARCH_CHARS).collect::<String>();
        let query = format!("track:{} artist:{}", short(track), short(artist));
        let response = self
            .request(Method::GET, "/search", |request| {
                request.query(&[("q", query.as_str()), ("type", "track"), ("limit", "10")])
            })
            .await;
        match response {
            Ok(response) => {
                let result: SearchResult = read(response).await?;
                let best = result.tracks.items.into_iter().next();
                Ok(best.and_then(TrackObject::into_track))
            }
            Err(SpotifyError::Refused { status, .. }) if status == StatusCode::NOT_FOUND => {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub async fn play(&self, track_id: &str) -> Result<(), SpotifyError> {
        let uri = format!("spotify:track:{}", check_id(track_id)?);
        self.request(Method::PUT, "/me/player/play", |request| {
            request.json(&json!({ "uris": [uri] }))
        })
        .await?;
        Ok(())
    }

    pub async fn playlists(&self) -> Result<Vec<PlaylistObject>, SpotifyError> {
        self.all_pages("/me/playlists?limit=50").await
    }

    /// Returns the id of the new playlist.
    pub async fn create_playlist(&self, name: &str) -> Result<String, SpotifyError> {
        let body =
            json!({ "name": name, "public": true, "collaborative": false, "description": "" });
        let response = self
            .request(Method::POST, "/me/playlists", |request| request.json(&body))
            .await?;
        Ok(read::<Created>(response).await?.id)
    }

    /// Uses `/items`: Spotify removed `/tracks`, which the original calls.
    pub async fn add_to_playlist(
        &self,
        playlist_id: &str,
        track_ids: &[String],
    ) -> Result<(), SpotifyError> {
        let path = format!("/playlists/{}/items", check_id(playlist_id)?);
        let uris = track_ids
            .iter()
            .map(|id| Ok(format!("spotify:track:{}", check_id(id)?)))
            .collect::<Result<Vec<_>, SpotifyError>>()?;
        for batch in uris.chunks(PLAYLIST_BATCH) {
            self.request(Method::POST, &path, |request| {
                request.json(&json!({ "uris": batch }))
            })
            .await?;
        }
        Ok(())
    }
}
