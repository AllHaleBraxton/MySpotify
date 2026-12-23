//! The application itself, on a free port, with a stand-in for Spotify.

use std::{path::PathBuf, time::Duration};

use app::{
    api::ApiError,
    server::{
        auth,
        config::Config,
        db::{import_jobs, users},
        http,
        state::AppState,
    },
};
use chrono::Utc;
use leptos::{config::LeptosOptions, server_fn::ServerFn};
use reqwest::{Client, RequestBuilder, Response, StatusCode, header, redirect::Policy};
use serde::{Serialize, de::DeserializeOwned};
use shared::import::{ImportJob, ImportStatus};
use sqlx::PgPool;
use uuid::Uuid;

use super::{TestResult, spotify::FakeSpotify};

pub const CLIENT_SECRET: &str = "secret-of-the-client";

pub struct Server {
    pub url: String,
    pub state: AppState,
    pub spotify: FakeSpotify,
    pub http: Client,
}

impl Server {
    pub async fn start(pool: &PgPool) -> TestResult<Self> {
        Self::start_with(pool, &[]).await
    }

    pub async fn start_with(pool: &PgPool, settings: &[(&str, &str)]) -> TestResult<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        let import_dir = std::env::temp_dir().join(format!("imports-{}", Uuid::new_v4()));
        let import_dir = import_dir.to_string_lossy();
        let config = Config::read(|name| {
            let fixed = match name {
                "PUBLIC_URL" => url.as_str(),
                "DATABASE_URL" => "postgres://user:secret-of-postgres@unused/db",
                "SPOTIFY_PUBLIC" => "client-id",
                "SPOTIFY_SECRET" => CLIENT_SECRET,
                "IMPORT_DIR" => &import_dir,
                "LOG_LEVEL" => "debug",
                _ => "",
            };
            let changed = settings.iter().find(|(setting, _)| *setting == name);
            Some(changed.map_or(fixed, |(_, value)| value).to_owned())
        })?;
        let options = LeptosOptions::builder()
            .output_name("your_spotify")
            .site_root(concat!(env!("CARGO_MANIFEST_DIR"), "/../public"))
            .build();

        let spotify = FakeSpotify::start().await?;
        let state = AppState::new(config, options, pool.clone(), spotify.addresses()).await?;
        let router = http::router(state.clone());
        tokio::spawn(async move { axum::serve(listener, router).await });
        Ok(Self {
            url,
            state,
            spotify,
            http: Client::builder().redirect(Policy::none()).build()?,
        })
    }

    pub fn get(&self, path: &str) -> RequestBuilder {
        self.http.get(format!("{}{path}", self.url))
    }

    pub fn post(&self, path: &str) -> RequestBuilder {
        self.http.post(format!("{}{path}", self.url))
    }

    /// A user with working Spotify tokens.
    pub async fn user(&self, name: &str) -> TestResult<Visitor<'_>> {
        let db = &self.state.db;
        let id = users::create(db, name, &format!("spotify-{name}")).await?;
        let ends = Utc::now() + chrono::Duration::hours(1);
        users::set_tokens(db, id, "secret-access-0", Some("secret-refresh-0"), ends).await?;
        let session = self.state.sessions.issue(id)?;
        let cookie = auth::session_cookie(&self.state, &session);
        Ok(Visitor {
            server: self,
            id,
            cookie: format!("{}={}", cookie.name(), cookie.value()),
        })
    }

    pub fn stranger(&self) -> Visitor<'_> {
        Visitor {
            server: self,
            id: Uuid::nil(),
            cookie: String::new(),
        }
    }

    pub fn uploaded_files(&self) -> TestResult<Vec<PathBuf>> {
        let Ok(folder) = std::fs::read_dir(&self.state.config.import_dir) else {
            return Ok(Vec::new());
        };
        Ok(folder
            .map(|entry| Ok(entry?.path()))
            .collect::<std::io::Result<_>>()?)
    }
}

/// Someone with a browser.
pub struct Visitor<'a> {
    pub server: &'a Server,
    pub id: Uuid,
    pub cookie: String,
}

impl Visitor<'_> {
    pub async fn get(&self, path: &str) -> TestResult<Response> {
        Ok(self
            .server
            .get(path)
            .header(header::COOKIE, &self.cookie)
            .send()
            .await?)
    }

    /// Calls a server function like the browser does.
    pub async fn call<F>(
        &self,
        function: F,
    ) -> TestResult<(StatusCode, Result<F::Output, ApiError>)>
    where
        F: ServerFn<Error = ApiError> + Serialize,
        F::Output: DeserializeOwned,
    {
        let response = self
            .server
            .post(F::PATH)
            .header(header::COOKIE, &self.cookie)
            .json(&function)
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        let result = if status.is_success() {
            Ok(serde_json::from_str(&text)?)
        } else {
            Err(serde_json::from_str(&text)?)
        };
        Ok((status, result))
    }

    /// The result of a call that has to work.
    pub async fn ask<F>(&self, function: F) -> TestResult<F::Output>
    where
        F: ServerFn<Error = ApiError> + Serialize,
        F::Output: DeserializeOwned,
    {
        Ok(self.call(function).await?.1?)
    }

    pub async fn upload(&self, kind: &str, files: &[impl AsRef<[u8]>]) -> TestResult<Response> {
        const BOUNDARY: &str = "end-of-part";
        let mut body = Vec::new();
        for file in files {
            let start = format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"imports\"; \
                 filename=\"../../evil.json\"\r\nContent-Type: application/json\r\n\r\n"
            );
            body.extend(start.as_bytes());
            body.extend(file.as_ref());
            body.extend(b"\r\n");
        }
        body.extend(format!("--{BOUNDARY}--\r\n").as_bytes());
        Ok(self
            .server
            .post(&format!("/import/{kind}"))
            .header(header::COOKIE, &self.cookie)
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={BOUNDARY}"),
            )
            .body(body)
            .send()
            .await?)
    }

    /// Waits until the newest import is over.
    pub async fn finished_import(&self) -> TestResult<ImportJob> {
        for _ in 0..200 {
            let jobs = import_jobs::list(&self.server.state.db, self.id).await?;
            if let Some(job) = jobs.into_iter().max_by_key(|job| job.created_at)
                && job.status != ImportStatus::Progress
            {
                return Ok(job);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Err("the import does not end".into())
    }
}
