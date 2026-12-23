//! What the container's log shows about new music. In its own file, because the
//! log is shared by all tests of a file.
#![cfg(feature = "ssr")]

mod common;

use app::server::{db::users, jobs::poller};
use chrono::Utc;
use common::{
    TestResult,
    log::Log,
    server::Server,
    spotify::{self, Answer},
};
use serde_json::json;
use sqlx::PgPool;

const RECENT: &str = "GET /v1/me/player/recently-played";

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn shows_each_round_of_polling(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let log = Log::start("app::server::jobs=info");
    let ann = server.user("ann").await?;
    users::rename(&pool, ann.id, "ann\n[eve]: no new music").await?;

    let play = json!({ "track": spotify::track("atrack1"), "played_at": Utc::now() });
    let answer = json!({ "items": [play], "next": null });
    // The second round gets the same play again.
    for _ in 0..2 {
        server
            .spotify
            .plan(RECENT, Answer::new(200, answer.clone()));
        poller::poll_everyone(&server.state).await;
    }
    server.spotify.plan(RECENT, Answer::new(500, json!({})));
    poller::poll_everyone(&server.state).await;

    let text = log.text();
    let messages: Vec<_> = text
        .lines()
        .filter_map(|line| line.split_once("poller: "))
        .map(|(_, message)| message.split(" error=").next().unwrap_or(message))
        .collect();
    let start = "[DbLoop] starting for 1 user";
    let name = "[ann [eve]: no new music]";
    assert_eq!(
        messages,
        [
            start,
            &format!("{name}: refreshing..."),
            &format!("{name}: imported 1 new play"),
            start,
            &format!("{name}: refreshing..."),
            &format!("{name}: no new music"),
            start,
            &format!("{name}: refreshing..."),
            &format!("{name}: poll failed"),
        ]
    );
    Ok(())
}
