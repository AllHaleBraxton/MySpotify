//! Uses the app with the most detailed log, and looks for secrets in the log
//! and in every answer. In its own file, because the log is shared by all tests
//! of a file.
#![cfg(feature = "ssr")]

mod common;

use app::{
    api::{
        account::{GeneratePublicToken, Me, SpotifyAccount},
        admin::Accounts,
        imports::{ImportFromMongodb, Imports},
    },
    server::{db::users, jobs::poller},
};
use bson::{doc, oid::ObjectId};
use chrono::Utc;
use common::{TestResult, backup::Backup, log::Log, server::Server, spotify::Answer};
use leptos::server_fn::ServerFn;
use serde_json::{Value, json};
use sqlx::PgPool;

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn secrets_stay_on_the_server(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let log = Log::start(&server.state.config.log_filter());

    let ann = server.user("ann").await?;
    let mut answers = String::new();

    // Every way in which tokens are used or fail
    let end_access =
        async || users::set_tokens(&pool, ann.id, "secret-old", None, Utc::now()).await;
    end_access().await?;
    let body = json!({});
    let mut requests = vec![(SpotifyAccount::PATH, body.clone())];
    requests.push((GeneratePublicToken::PATH, body.clone()));
    requests.push((Me::PATH, json!({ "token": "secret-guess" })));
    requests.push((Accounts::PATH, json!({ "token": null })));
    for path in ["secret-wrong:secret-pass@127.0.0.1:1", "secret-pass@@bad"] {
        let url = format!("mongodb://{path}/x");
        requests.push((
            ImportFromMongodb::PATH,
            json!({ "connection_string": url, "unknown": "create" }),
        ));
    }
    requests.push((Imports::PATH, body.clone()));
    for (path, body) in requests {
        let request = server.post(path).header("cookie", &ann.cookie).json(&body);
        answers += &request.send().await?.text().await?;
    }
    for path in [
        "/",
        "/me",
        "/me?token=secret-guess",
        "/accounts",
        "/metrics",
        "/oauth/spotify/callback?code=secret-code&state=secret-state",
        "/no-such-page?token=secret-guess",
    ] {
        answers += &ann.get(path).await?.text().await?;
    }
    // A backup with tokens, and files that are none
    let user = doc! {
        "_id": ObjectId::new(), "username": "bob", "spotifyId": "bob",
        "accessToken": "secret-backup-1", "refreshToken": "secret-backup-2",
    };
    let wrong = doc! { "id": ["secret-id"], "name": "secret-name" };
    let backup = Backup::new()
        .with("users", vec![user])
        .with("tracks", vec![wrong])
        .migrated()
        .bytes()?;
    for file in [&backup[..], b"secret-file", &backup[..backup.len() - 9]] {
        answers += &ann
            .upload("mongodb?unknown=create", &[file])
            .await?
            .text()
            .await?;
        answers += &format!("{:?}", ann.finished_import().await?);
    }
    end_access().await?;
    for body in [
        json!({ "error": "invalid_grant" }),
        // Another format than expected, with a token in it
        json!({ "access_token": ["secret-odd"] }),
    ] {
        let status = if body["error"].is_null() { 200 } else { 500 };
        server
            .spotify
            .plan("POST /api/token", Answer::new(status, body));
        poller::poll_everyone(&server.state).await;
    }
    answers += &format!("{:?}", server.state.config);
    answers += &format!("{:?}", users::tokens(&pool, ann.id).await?);

    let log = log.text();
    // The log works, and shows what happened.
    for expected in [
        "path=\"/me\"",
        "poll failed",
        "MongoDB cannot be read",
        "MongoDB import finished",
    ] {
        assert!(
            log.contains(expected),
            "{expected} is not in the log:\n{log}"
        );
    }
    let key: String = sqlx::query_scalar("SELECT jwt_private_key FROM private_data")
        .fetch_one(&pool)
        .await?;
    let session = ann.cookie.split_once('=').map(|(_, token)| token);
    for text in [&log, &answers] {
        for secret in ["secret-", &key, session.ok_or("no session")?] {
            let line = text.lines().find(|line| line.contains(secret));
            assert_eq!(line, None, "contains {secret}");
        }
    }
    let user: Value = ann.get("/me").await?.json().await?;
    assert_eq!(user["user"]["username"], "ann");
    Ok(())
}
