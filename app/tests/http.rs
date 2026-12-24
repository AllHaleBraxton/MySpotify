//! Login, permissions, security headers and metrics, as a browser sees them.
#![cfg(feature = "ssr")]

mod common;

use app::{
    api::{
        ApiError,
        account::{
            BlacklistArtist, ChangeUsername, DeletePublicToken, GeneratePublicToken, LogOut,
            LogOutEverywhere, Me, UnblacklistArtist, UpdateSettings,
        },
        admin::{Accounts, DeleteAccount, MergeAccounts, Preferences, SetAdmin, UpdatePreferences},
        affinity::AffinityTracks,
        imports::{ImportFromMongodb, Imports},
        playback::Play,
        playlists::Playlists,
        stats::SongsPer,
    },
    server::{
        db::{instance, users},
        secret::Secret,
        session::Sessions,
    },
};
use common::{TestResult, server::Server, spotify::Answer};
use leptos::server_fn::ServerFn;
use reqwest::{Response, StatusCode, Url, header};
use serde_json::json;
use shared::{
    import::UnknownAccounts,
    stats::{AffinityMode, Interval, TimeSplit},
    user::{GlobalPreferencesUpdate, SettingsUpdate},
};
use sqlx::PgPool;
use uuid::Uuid;

fn header<'a>(response: &'a Response, name: &str) -> &'a str {
    let value = response.headers().get(name);
    value.and_then(|value| value.to_str().ok()).unwrap_or("")
}

fn cookies(response: &Response) -> Vec<String> {
    let cookies = response.headers().get_all(header::SET_COOKIE);
    let text = cookies.iter().filter_map(|cookie| cookie.to_str().ok());
    text.map(str::to_owned).collect()
}

/// The `name=value` part of a cookie that a response sets.
fn cookie(response: &Response, name: &str) -> TestResult<String> {
    cookies(response)
        .iter()
        .filter_map(|cookie| cookie.split(';').next())
        .find(|cookie| cookie.starts_with(&format!("{name}=")))
        .map(str::to_owned)
        .ok_or_else(|| format!("no cookie {name}").into())
}

/// Leaves for Spotify and comes back. Returns the last response.
async fn log_in(server: &Server) -> TestResult<Response> {
    let leaving = server.get("/oauth/spotify").send().await?;
    assert_eq!(leaving.status(), StatusCode::SEE_OTHER);
    let target = Url::parse(header(&leaving, "location"))?;
    assert_eq!(target.path(), "/authorize");
    let query: std::collections::HashMap<_, _> = target.query_pairs().into_owned().collect();
    assert_eq!(query["client_id"], "client-id");
    assert_eq!(
        query["redirect_uri"],
        format!("{}/oauth/spotify/callback", server.url)
    );
    let state = &query["state"];
    Ok(server
        .get(&format!(
            "/oauth/spotify/callback?code=secret-code&state={state}"
        ))
        .header(header::COOKIE, cookie(&leaving, "oauth")?)
        .send()
        .await?)
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn logs_in_through_spotify(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let back = log_in(&server).await?;
    assert_eq!(header(&back, "location"), format!("{}/", server.url));
    let session = cookies(&back)
        .into_iter()
        .find(|cookie| cookie.starts_with("token="))
        .ok_or("no session")?;
    assert!(session.contains("HttpOnly") && session.contains("SameSite=Lax"));
    // 30 days, also when the browser is closed
    assert!(session.contains("Max-Age=2592000"), "{session}");
    // The state works only once.
    assert!(cookie(&back, "oauth")?.ends_with('='));

    let mut ann = server.stranger();
    ann.cookie = cookie(&back, "token")?;
    let user = ann.ask(Me { token: None }).await?.ok_or("not logged in")?;
    assert_eq!((user.username.as_str(), user.admin), ("Ann", true));

    // Logging in again finds the same user.
    log_in(&server).await?;
    assert_eq!(users::accounts(&pool).await?.len(), 1);

    let out = server.post(LogOut::PATH).json(&json!({})).send().await?;
    assert_eq!(cookie(&out, "token")?, "token=");
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn refuses_logins_that_started_elsewhere(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    for (query, cookie) in [
        ("code=secret-code&state=a", ""),
        ("code=secret-code&state=a", "oauth=b"),
        // Someone pressed "Cancel" at Spotify.
        ("error=access_denied&state=a", "oauth=a"),
        ("code=x", ""),
    ] {
        let path = format!("/oauth/spotify/callback?{query}");
        let request = server.get(&path).header(header::COOKIE, cookie);
        let response = request.send().await?;
        let login = format!("{}/login?failed=true", server.url);
        assert_eq!(header(&response, "location"), login);
        assert!(!cookies(&response).iter().any(|c| c.starts_with("token=")));
    }
    let page = server
        .get("/login?failed=true")
        .send()
        .await?
        .text()
        .await?;
    assert!(page.contains("The login was not completed"));
    assert!(server.spotify.routes().is_empty());
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn new_users_need_open_registrations(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let closed = GlobalPreferencesUpdate {
        allow_registrations: Some(false),
        ..Default::default()
    };
    instance::update_preferences(&pool, closed).await?;
    let back = log_in(&server).await?;
    assert!(header(&back, "location").ends_with("/registrations-disabled"));
    assert!(users::accounts(&pool).await?.is_empty());

    // Known users still get in.
    users::create(&pool, "Ann", "spotify-ann").await?;
    cookie(&log_in(&server).await?, "token")?;

    // A failure at Spotify ends at the login page.
    let refused = Answer::new(400, json!({ "error": "invalid_grant" }));
    server.spotify.plan("POST /api/token", refused);
    let back = log_in(&server).await?;
    assert!(header(&back, "location").ends_with("/login?failed=true"));
    assert!(cookie(&back, "token").is_err());
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn logs_out_everywhere(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let bob = server.user("bob").await?;
    // A browser that logged out has only forgotten its own cookie.
    ann.ask(LogOut {}).await?;
    assert!(ann.ask(Me { token: None }).await?.is_some());

    let out = server
        .post(LogOutEverywhere::PATH)
        .header(header::COOKIE, &ann.cookie)
        .json(&json!({}))
        .send()
        .await?;
    assert_eq!(cookie(&out, "token")?, "token=");
    assert_eq!(ann.ask(Me { token: None }).await?, None);
    assert!(bob.ask(Me { token: None }).await?.is_some());
    // Logging in again works at once.
    let mut again = server.stranger();
    let session = app::server::auth::new_session(&server.state, ann.id).await?;
    again.cookie = format!("token={}", session.value());
    assert!(again.ask(Me { token: None }).await?.is_some());
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn using_the_app_renews_the_session(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let is_renewed = async |path: &str, session: &str| -> TestResult<bool> {
        let request = server.get(path).header(header::COOKIE, session);
        Ok(cookie(&request.send().await?, "token").is_ok())
    };
    assert!(!is_renewed("/", &ann.cookie).await?);

    // One with an hour left
    let key = Secret::new(instance::jwt_key(&pool, "").await?);
    let short = Sessions::new(&key, chrono::Duration::hours(1))?;
    let old = format!("token={}", short.issue(ann.id, 0)?.token.expose());
    assert!(is_renewed("/", &old).await?);
    let call = server.post(Me::PATH).header(header::COOKIE, &old);
    let answer = call.json(&Me { token: None }).send().await?;
    let mut renewed = server.stranger();
    renewed.cookie = cookie(&answer, "token")?;
    assert!(renewed.ask(Me { token: None }).await?.is_some());
    // Caches may keep other files, and "log out" has the last word.
    assert!(!is_renewed("/robots.txt", &old).await?);
    let out = server.post(LogOut::PATH).header(header::COOKIE, &old);
    let out = out.json(&json!({})).send().await?;
    assert_eq!(cookies(&out).len(), 1);
    assert_eq!(cookie(&out, "token")?, "token=");

    users::end_sessions(&pool, ann.id).await?;
    assert!(!is_renewed("/login", &old).await?);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn a_blocked_login_shows_how_long_to_wait(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    server.spotify.plan(
        "GET /v1/me",
        Answer {
            status: 429,
            retry_after: Some("8329"),
            body: json!({ "error": { "reason": "QUOTA_EXCEEDED" } }),
        },
    );
    let request = server.get("/oauth/spotify/callback?code=x&state=a");
    let back = request.header(header::COOKIE, "oauth=a").send().await?;
    let page = header(&back, "location").replace(&server.url, "");
    assert_eq!(page, "/login?failed=true&wait=139");
    assert!(cookie(&back, "token").is_err());
    let page = server.get(&page).send().await?.text().await?;
    assert!(page.contains("Please try again in 2 h 19 min"));
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn guards_every_function(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let bob = server.user("bob").await?;
    let nobody = server.stranger();
    let refused = (StatusCode::UNAUTHORIZED, ApiError::NotLogged);

    macro_rules! assert_refused {
        ($visitor:expr, $expected:expr, $($function:expr),+ $(,)?) => {$(
            let (status, result) = $visitor.call($function).await?;
            let name = stringify!($function);
            assert_eq!((status, result.err()), ($expected.0, Some($expected.1)), "{name}");
        )+};
    }
    let interval = Interval {
        start: common::time("2024-01-01T00:00:00Z")?,
        end: common::time("2024-02-01T00:00:00Z")?,
    };
    let bad_token = Some("unknown".to_owned());
    assert_refused!(
        nobody,
        refused,
        UpdateSettings {
            update: SettingsUpdate::default()
        },
        ChangeUsername {
            new_name: "new".to_owned()
        },
        GeneratePublicToken {},
        DeletePublicToken {},
        LogOutEverywhere {},
        BlacklistArtist {
            artist_id: "a1".to_owned()
        },
        UnblacklistArtist {
            artist_id: "a1".to_owned()
        },
        Imports {},
        Playlists {},
        Play {
            track_id: "t1".to_owned()
        },
        AffinityTracks {
            user_ids: vec![ann.id],
            interval,
            mode: AffinityMode::Average
        },
        Accounts {
            token: bad_token.clone()
        },
        SongsPer {
            token: bad_token,
            interval,
            split: TimeSplit::All
        },
        SetAdmin {
            user_id: ann.id,
            admin: false
        },
        DeleteAccount { user_id: ann.id },
        MergeAccounts {
            from: ann.id,
            into: ann.id
        },
        ImportFromMongodb {
            connection_string: "mongodb://x".to_owned(),
            unknown: UnknownAccounts::Create,
        },
    );
    let not_admin = (StatusCode::FORBIDDEN, ApiError::NotAdmin);
    assert_refused!(
        bob,
        not_admin,
        SetAdmin {
            user_id: bob.id,
            admin: true
        },
        DeleteAccount { user_id: ann.id },
        MergeAccounts {
            from: ann.id,
            into: ann.id
        },
        ImportFromMongodb {
            connection_string: "mongodb://x".to_owned(),
            unknown: UnknownAccounts::Create,
        },
        UpdatePreferences {
            update: GlobalPreferencesUpdate::default()
        },
    );
    assert_eq!(nobody.ask(Me { token: None }).await?, None);
    nobody.ask(Preferences {}).await?;

    // A public link opens the statistics, and nothing else.
    let token = ann.ask(GeneratePublicToken {}).await?;
    let guest = nobody
        .ask(Me {
            token: Some(token.clone()),
        })
        .await?;
    assert_eq!(guest.map(|user| user.id), Some(ann.id));
    nobody
        .ask(SongsPer {
            token: Some(token.clone()),
            interval,
            split: TimeSplit::All,
        })
        .await?;
    let path = format!("/import/privacy?token={token}");
    let upload = server.post(&path).body("").send().await?;
    assert_eq!(upload.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        nobody.upload("privacy", &["[]"]).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    // A backup brings in all users.
    for (visitor, status) in [
        (&nobody, StatusCode::UNAUTHORIZED),
        (&bob, StatusCode::FORBIDDEN),
    ] {
        let upload = visitor.upload("mongodb", &["[]"]).await?;
        assert_eq!(upload.status(), status);
    }

    // Admins can do these, but one admin has to stay.
    let last = SetAdmin {
        user_id: ann.id,
        admin: false,
    };
    assert_refused!(
        ann,
        (StatusCode::BAD_REQUEST, ApiError::CannotHaveZeroAdmin),
        last
    );
    // The own account would be gone.
    for from in [ann.id, bob.id] {
        let own = MergeAccounts { from, into: from };
        assert_eq!(ann.call(own).await?.1, Err(ApiError::Malformed));
    }
    let own = MergeAccounts {
        from: ann.id,
        into: bob.id,
    };
    assert_eq!(ann.call(own).await?.1, Err(ApiError::Malformed));
    ann.ask(DeleteAccount { user_id: bob.id }).await?;
    let gone = DeleteAccount {
        user_id: Uuid::new_v4(),
    };
    assert_refused!(ann, (StatusCode::NOT_FOUND, ApiError::NotFound), gone);
    // Sessions of deleted users end.
    assert_refused!(bob, refused, Imports {});
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn checks_settings(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let timezone = |name: Option<&str>| UpdateSettings {
        update: SettingsUpdate {
            timezone: Some(name.map(str::to_owned)),
            ..Default::default()
        },
    };
    ann.ask(timezone(Some("Asia/Tokyo"))).await?;
    let (status, _) = ann.call(timezone(Some("Mars/Base"))).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let user = ann.ask(Me { token: None }).await?.ok_or("not logged in")?;
    assert_eq!(user.settings.timezone.as_deref(), Some("Asia/Tokyo"));
    ann.ask(timezone(None)).await?;

    let short = ChangeUsername {
        new_name: "x".to_owned(),
    };
    assert_eq!(ann.call(short).await?.1, Err(ApiError::Malformed));
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn pages_allow_only_scripts_with_their_nonce(pool: PgPool) -> TestResult {
    let ancestors = [("FRAME_ANCESTORS", "https://frame.test")];
    let server = Server::start_with(&pool, &ancestors).await?;
    let mut nonces = Vec::new();
    // The second address is answered by the fallback.
    for path in ["/", "/no/such/page"] {
        let page = server.get(path).send().await?;
        let policy = header(&page, "content-security-policy").to_owned();
        let nonce = policy
            .split_once("'nonce-")
            .and_then(|(_, rest)| rest.split_once('\''))
            .map(|(nonce, _)| nonce.to_owned())
            .ok_or("no nonce")?;
        assert!(nonce.len() >= 22, "128 bits in Base64");
        assert!(policy.contains("frame-ancestors https://frame.test"));
        assert!(policy.contains("object-src 'none'"));
        // Proxies that rewrite scripts would lose the nonces.
        assert!(header(&page, "cache-control").contains("no-transform"));
        let scripts = policy.split(';').find(|rule| rule.contains("script-src"));
        assert!(
            !scripts
                .ok_or("no rule for scripts")?
                .contains("unsafe-inline")
        );

        let html = page.text().await?;
        let scripts: Vec<_> = html.split("<script").skip(1).collect();
        assert!(!scripts.is_empty());
        for script in scripts {
            let tag = script.split('>').next().unwrap_or_default();
            assert!(tag.contains(&format!("nonce=\"{nonce}\"")), "{path}: {tag}");
        }
        nonces.push(nonce);
    }
    assert_ne!(nonces[0], nonces[1]);

    for path in ["/global/preferences", "/static/your_spotify_1200.png"] {
        let response = server.get(path).send().await?;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let policy = header(&response, "content-security-policy");
        assert!(policy.starts_with("default-src 'none'"), "{path}");
        assert_eq!(header(&response, "x-content-type-options"), "nosniff");
    }
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn cookies_are_secure_over_https(pool: PgPool) -> TestResult {
    let https = [("PUBLIC_URL", "https://music.test")];
    let server = Server::start_with(&pool, &https).await?;
    let leaving = server.get("/oauth/spotify").send().await?;
    assert!(cookies(&leaving)[0].contains("Secure"));
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn other_sites_need_permission_to_read(pool: PgPool) -> TestResult {
    let allowed = [("CORS", "https://widget.test")];
    let server = Server::start_with(&pool, &allowed).await?;
    let origin_allowed = async |path: &str, origin: &str| -> TestResult<String> {
        let request = server.get(path).header(header::ORIGIN, origin);
        let response = request.send().await?;
        Ok(header(&response, "access-control-allow-origin").to_owned())
    };
    let known = "https://widget.test";
    assert_eq!(origin_allowed("/me", known).await?, known);
    assert_eq!(origin_allowed("/me", "https://evil.test").await?, "");
    assert_eq!(origin_allowed("/", known).await?, "");
    Ok(())
}

// Bug: the original labelled metrics with the full address of each request.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn metrics_use_route_names(pool: PgPool) -> TestResult {
    let login = [
        ("PROMETHEUS_USERNAME", "prom"),
        ("PROMETHEUS_PASSWORD", "secret"),
    ];
    let server = Server::start_with(&pool, &login).await?;
    for path in [
        "/artist/a1/stats?token=public-token",
        "/artist/a2/stats",
        "/wp-login.php",
        "/another-guess",
    ] {
        server.get(path).send().await?;
    }
    let odd = reqwest::Method::from_bytes(b"MADEUP")?;
    server.http.request(odd, &server.url).send().await?;

    let metrics = |user, password: &str| {
        let password = password.to_owned();
        server
            .get("/metrics")
            .basic_auth(user, Some(password))
            .send()
    };
    let text = metrics("prom", "secret").await?.text().await?;
    let line = |route: &str, status: u16, count: u32| {
        format!(
            "http_requests_total{{endpoint=\"{route}\",method=\"GET\",status=\"{status}\"}} {count}"
        )
    };
    assert!(text.contains(&line("/artist/{id}/stats", 401, 2)), "{text}");
    assert!(text.contains("endpoint=\"other\""), "{text}");
    for secret in ["a1", "public-token", "wp-login", "MADEUP"] {
        assert!(!text.contains(secret), "{secret}: {text}");
    }

    for (user, password) in [("prom", "wrong"), ("wrong", "secret"), ("", "")] {
        assert_eq!(
            metrics(user, password).await?.status(),
            StatusCode::UNAUTHORIZED
        );
    }
    // Without a password in the settings, nobody gets in.
    let closed = Server::start(&pool).await?;
    let response = closed
        .get("/metrics")
        .basic_auth("", Some(""))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn health_follows_the_database(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let healthy = server.get("/health").send().await?;
    assert_eq!(healthy.status(), StatusCode::OK);
    let healthy: serde_json::Value = healthy.json().await?;
    assert_eq!(
        healthy,
        json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") })
    );

    pool.close().await;
    let broken = server.get("/health").send().await?;
    assert_eq!(broken.status(), StatusCode::SERVICE_UNAVAILABLE);
    Ok(())
}
