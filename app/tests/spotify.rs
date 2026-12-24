//! Requests to Spotify: tokens, pauses, and what the app does with the answers.
#![cfg(feature = "ssr")]

mod common;

use std::time::Instant;

use app::{
    api::{
        ApiError,
        account::SpotifyAccount,
        playback::Play,
        playlists::{FillPlaylist, Playlists},
    },
    server::{
        db::{instance, plays, users},
        spotify::SpotifyError,
    },
};
use chrono::Utc;
use common::{
    TestResult,
    server::{CLIENT_SECRET, Server, Visitor},
    spotify::Answer,
};
use reqwest::StatusCode;
use serde_json::{Value, json};
use shared::{
    playlist::{PlaylistRequest, PlaylistSource, PlaylistTarget},
    stats::{AffinityMode, Interval},
    user::GlobalPreferencesUpdate,
};
use sqlx::PgPool;
use uuid::Uuid;

const TOKEN: &str = "POST /api/token";

async fn end_access_token(server: &Server, user: Uuid) -> TestResult {
    let now = Utc::now();
    Ok(users::set_tokens(&server.state.db, user, "old", None, now).await?)
}

async fn refresh_token(server: &Server, user: Uuid) -> TestResult<Option<String>> {
    let tokens = users::tokens(&server.state.db, user).await?;
    Ok(tokens.ok_or("no user")?.refresh_token)
}

// Bug 1: the original parsed the body of a 429 answer as the result.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn repeats_a_request_after_the_pause_spotify_asks_for(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    server.spotify.plan(
        "GET /v1/tracks/xtrack1",
        Answer {
            status: 429,
            retry_after: Some("1"),
            body: json!({ "error": { "message": "API rate limit exceeded" } }),
        },
    );
    let start = Instant::now();
    let client = server.state.spotify.as_user(&pool, ann.id);
    let track = client.track("xtrack1").await?.ok_or("no track")?;
    assert_eq!(track.album_id, "xalbum");
    assert!(start.elapsed().as_millis() >= 1000);
    assert_eq!(server.spotify.requests("GET /v1/tracks/xtrack1").len(), 2);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn does_not_wait_for_hours(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    server.spotify.plan(
        "PUT /v1/me/player/play",
        Answer {
            status: 429,
            retry_after: Some("7200"),
            body: json!({}),
        },
    );
    for _ in 0..2 {
        let play = Play {
            track_id: "xtrack1".to_owned(),
        };
        let (status, result) = ann.call(play).await?;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(result, Err(ApiError::SpotifyBusy));
    }
    // The second call did not even ask.
    assert_eq!(server.spotify.routes(), ["PUT /v1/me/player/play"]);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn a_used_up_quota_stops_only_requests_of_its_kind(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    // Even a short pause is no reason to try again.
    server.spotify.plan(
        "GET /v1/search",
        Answer {
            status: 429,
            retry_after: Some("30"),
            body: json!({ "error": { "status": 429, "reason": "QUOTA_EXCEEDED" } }),
        },
    );
    let client = server.state.spotify.as_user(&pool, ann.id);
    let start = Instant::now();
    let error = client
        .search("Song", "Artist")
        .await
        .err()
        .ok_or("no error")?;
    assert_eq!(
        error.to_string(),
        "Spotify allows no requests of the kind \"search\" for 30 s"
    );
    assert!(client.track("xtrack1").await?.is_some());
    assert!(client.profile().await.is_ok());
    assert!(start.elapsed().as_secs() < 10);
    assert_eq!(server.spotify.requests("GET /v1/search").len(), 1);
    Ok(())
}

// Bug: the original kept the old refresh token, which can stop working.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn stores_a_new_refresh_token(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    end_access_token(&server, ann.id).await?;
    ann.ask(SpotifyAccount {}).await?;
    assert_eq!(
        refresh_token(&server, ann.id).await?.as_deref(),
        Some("secret-refresh-1")
    );

    let refresh = &server.spotify.requests(TOKEN)[0];
    assert!(refresh.body.contains("refresh_token=secret-refresh-0"));
    assert!(refresh.authorization.starts_with("Basic "));
    assert_eq!(refresh.query, "");
    assert!(!refresh.body.contains(CLIENT_SECRET));
    let profile = &server.spotify.requests("GET /v1/me")[0];
    assert_eq!(profile.authorization, "Bearer secret-access-1");

    // Without a new one, the old one stays.
    end_access_token(&server, ann.id).await?;
    let answer = json!({ "access_token": "secret-access-x", "expires_in": 3600 });
    server.spotify.plan(TOKEN, Answer::new(200, answer));
    ann.ask(SpotifyAccount {}).await?;
    assert_eq!(
        refresh_token(&server, ann.id).await?.as_deref(),
        Some("secret-refresh-1")
    );
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn refreshes_once_for_requests_at_the_same_time(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    end_access_token(&server, ann.id).await?;
    let (a, b, c) = tokio::join!(
        ann.ask(SpotifyAccount {}),
        ann.ask(SpotifyAccount {}),
        ann.ask(SpotifyAccount {}),
    );
    for profile in [a, b, c] {
        assert_eq!(profile?.id, "spotify-ann");
    }
    assert_eq!(server.spotify.requests(TOKEN).len(), 1);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn asks_for_a_new_login_when_access_has_ended(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;

    // Wrong credentials of the app are not the user's fault: the token stays.
    end_access_token(&server, ann.id).await?;
    server.spotify.plan(
        TOKEN,
        Answer::new(400, json!({ "error": "invalid_client" })),
    );
    assert_eq!(ann.call(SpotifyAccount {}).await?.1, Err(ApiError::Spotify));
    assert!(refresh_token(&server, ann.id).await?.is_some());

    server
        .spotify
        .plan(TOKEN, Answer::new(400, json!({ "error": "invalid_grant" })));
    for _ in 0..2 {
        let (_, result) = ann.call(SpotifyAccount {}).await?;
        assert_eq!(result, Err(ApiError::SpotifyLoginRequired));
    }
    assert_eq!(refresh_token(&server, ann.id).await?, None);
    assert_eq!(server.spotify.requests(TOKEN).len(), 2);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn sends_tokens_only_to_spotify(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let elsewhere = json!({ "items": [], "next": "https://evil.test/v1/me/playlists" });
    server
        .spotify
        .plan("GET /v1/me/playlists", Answer::new(200, elsewhere));
    let client = server.state.spotify.as_user(&pool, ann.id);
    assert!(matches!(
        client.playlists().await,
        Err(SpotifyError::UnexpectedAnswer(_))
    ));
    // Ids cannot lead to other addresses.
    assert!(client.track("../me").await?.is_none());
    assert!(matches!(
        client.add_to_playlist("a/b", &[]).await,
        Err(SpotifyError::InvalidId)
    ));
    assert_eq!(server.spotify.routes(), ["GET /v1/me/playlists"]);
    Ok(())
}

fn sent_uris(server: &Server, playlist: &str) -> TestResult<Vec<usize>> {
    server
        .spotify
        .requests(&format!("POST /v1/playlists/{playlist}/items"))
        .iter()
        .map(|request| {
            let body: Value = serde_json::from_str(&request.body)?;
            Ok(body["uris"].as_array().ok_or("no uris")?.len())
        })
        .collect()
}

async fn fill(
    visitor: &Visitor<'_>,
    target: PlaylistTarget,
    source: PlaylistSource,
) -> TestResult<(StatusCode, Result<(), ApiError>)> {
    let request = PlaylistRequest { target, source };
    visitor.call(FillPlaylist { request }).await
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn fills_playlists(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;

    // Both pages, without the playlist of someone else.
    let own: Vec<_> = ann
        .ask(Playlists {})
        .await?
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(own, ["p1", "p3"]);

    // 100 tracks per request, and none twice.
    let mut ids: Vec<_> = (0..250).map(|number| format!("xtrack{number}")).collect();
    ids.push("xtrack0".to_owned());
    let existing = PlaylistTarget::Existing {
        id: "p1".to_owned(),
    };
    fill(&ann, existing.clone(), PlaylistSource::Tracks { ids })
        .await?
        .1?;
    assert_eq!(sent_uris(&server, "p1")?, [100, 100, 50]);

    let mut conn = pool.acquire().await?;
    let tracks = common::small_catalog(&mut conn).await?;
    let at = common::time("2024-01-05T00:00:00Z")?;
    let listened = [
        common::play(ann.id, &tracks[0], at),
        common::play(ann.id, &tracks[2], at),
    ];
    plays::insert(&mut conn, &listened).await?;
    let interval = Interval {
        start: common::time("2024-01-01T00:00:00Z")?,
        end: common::time("2024-02-01T00:00:00Z")?,
    };
    let unnamed = PlaylistTarget::New { name: None };
    let top = PlaylistSource::Top {
        interval,
        count: 10,
    };
    fill(&ann, unnamed.clone(), top).await?.1?;
    let of_artist = PlaylistSource::TopOfArtist {
        artist_id: "a1".to_owned(),
        count: 10,
    };
    fill(&ann, unnamed, of_artist).await?.1?;
    assert_eq!(sent_uris(&server, "newplaylist")?, [2, 1]);
    let created = server.spotify.requests("POST /v1/me/playlists");
    assert!(
        created[0]
            .body
            .contains("Top songs • 01/01/2024 to 02/01/2024")
    );
    assert!(created[1].body.contains("My top of Artist a1"));

    let nothing = PlaylistSource::Tracks { ids: Vec::new() };
    let (status, _) = fill(&ann, existing, nothing).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    Ok(())
}

// Bug: the original did not check the affinity setting for playlists.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn affinity_playlists_need_permission(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let bob = server.user("bob").await?;
    let mut conn = pool.acquire().await?;
    let tracks = common::small_catalog(&mut conn).await?;
    let at = common::time("2024-01-05T00:00:00Z")?;
    let listened = [ann.id, bob.id].map(|user| common::play(user, &tracks[0], at));
    plays::insert(&mut conn, &listened).await?;
    let source = PlaylistSource::Affinity {
        interval: Interval {
            start: common::time("2024-01-01T00:00:00Z")?,
            end: common::time("2024-02-01T00:00:00Z")?,
        },
        count: 10,
        user_ids: vec![ann.id, bob.id],
        mode: AffinityMode::Average,
    };
    let target = PlaylistTarget::New {
        name: Some("Us".to_owned()),
    };
    let allow = |allow_affinity| GlobalPreferencesUpdate {
        allow_affinity: Some(allow_affinity),
        ..Default::default()
    };

    instance::update_preferences(&pool, allow(false)).await?;
    let (status, result) = fill(&ann, target.clone(), source.clone()).await?;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(result, Err(ApiError::AffinityNotAllowed));
    assert!(server.spotify.routes().is_empty());

    instance::update_preferences(&pool, allow(true)).await?;
    fill(&ann, target, source).await?.1?;
    assert_eq!(sent_uris(&server, "newplaylist")?, [1]);
    Ok(())
}
