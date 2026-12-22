//! Compares the REST routes with recorded answers of the original server.
//! See `golden/README.md`.
#![cfg(feature = "ssr")]

mod common;

use app::server::mongo_import;
use common::{TestResult, server::Server};
use reqwest::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

/// Left out on purpose, as `MIGRATION.md` explains.
const REMOVED: [&str; 4] = ["expiresIn", "lastTimestamp", "lastImport", "trackIds"];

/// Only the pages use these, through server functions.
const NOT_IN_REST: [&str; 3] = ["/imports", "/spotify/playlists", "/spotify/collaborative/"];

/// MongoDB returned these, or those with equal counts, in any order.
const UNORDERED: [&str; 3] = [".full_artists", ".items", ".bestPeriod"];

fn sorted(at: &str, list: &[Value]) -> Vec<Value> {
    let mut list = list.to_vec();
    let is_catalog = |item: &Value| item["uri"].is_string() || item["username"].is_string();
    let several_ids = at.is_empty() && list.iter().all(is_catalog);
    if several_ids || UNORDERED.iter().any(|name| at.ends_with(name)) {
        list.sort_by_key(|item| {
            ["username", "id", "itemId", "_id"]
                .map(|key| &item[key])
                .map(Value::to_string)
        });
    }
    list
}

/// Whether a field has to be there. MongoDB also gave ids to parts of documents,
/// and the recorded users had no first listen.
fn is_optional(at: &str, key: &str) -> bool {
    let part = at.is_empty() || at.ends_with("Infos");
    REMOVED.contains(&key) || key == "firstListenedAt" || (key == "_id" && part)
        // Of "bestPeriod": parts of a date, although it is called "artist"
        || (key == "artist" && at.contains(".bestPeriod["))
}

/// Lists where `actual` differs. Object ids were replaced in the recording.
fn differences(at: &str, expected: &Value, actual: &Value, found: &mut Vec<String>) {
    match (expected, actual) {
        (Value::String(id), actual) if id == "<object id>" && !actual.is_null() => {}
        (Value::Object(expected), Value::Object(actual)) => {
            for (key, value) in expected {
                match actual.get(key) {
                    Some(actual) => differences(&format!("{at}.{key}"), value, actual, found),
                    None if is_optional(at, key) => {}
                    None => found.push(format!("{at}.{key} is missing")),
                }
            }
            for key in actual.keys().filter(|key| !expected.contains_key(*key)) {
                if is_optional(at, key) {
                    continue;
                }
                found.push(format!("{at}.{key} is new"));
            }
        }
        (Value::Array(expected), Value::Array(actual)) if expected.len() == actual.len() => {
            let pairs = sorted(at, expected).into_iter().zip(sorted(at, actual));
            for (index, (expected, actual)) in pairs.enumerate() {
                differences(&format!("{at}[{index}]"), &expected, &actual, found);
            }
        }
        (Value::Number(a), Value::Number(b))
            if a.as_f64()
                .zip(b.as_f64())
                .is_some_and(|(a, b)| (a - b).abs() < 1e-9) => {}
        _ if expected == actual => {}
        _ => {
            let short = |value: &Value| value.to_string().chars().take(80).collect::<String>();
            found.push(format!(
                "{at}: {} is now {}",
                short(expected),
                short(actual)
            ));
        }
    }
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn answers_like_the_original(pool: PgPool) -> TestResult {
    let source = common::mongo().await?;
    common::load_dataset(&source).await?;
    mongo_import::run(&source, &pool, |_| ()).await?;
    source.drop().await?;
    let server = Server::start(&pool).await?;

    let recorded: Vec<Value> = serde_json::from_str(include_str!("golden/rest.json"))?;
    assert!(recorded.len() > 60);
    let mut wrong = Vec::new();
    for expected in &recorded {
        let path = expected["path"].as_str().ok_or("no path")?;
        if NOT_IN_REST.iter().any(|start| path.starts_with(start)) {
            continue;
        }
        let response = server.get(path).send().await?;
        let status = response.status().as_u16();
        let text = response.text().await?;
        if json!(status) != expected["status"] {
            wrong.push(format!("{path}: {} is now {status}", expected["status"]));
            continue;
        }
        // Recorded as null when there was no body
        let actual = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text)?
        };
        let mut found = Vec::new();
        differences("", &expected["body"], &actual, &mut found);
        found.truncate(4);
        wrong.extend(
            found
                .iter()
                .map(|difference| format!("{path}: {difference}")),
        );
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // Not recorded: the original counted only the first day.
    let token = "token=11111111-2222-4333-8444-555555555555";
    let all = format!("start=2000&end=2100&{token}");
    let count = async |path: &str| -> TestResult<Value> {
        Ok(server
            .get(&format!("{path}{all}"))
            .send()
            .await?
            .json()
            .await?)
    };
    let listened = count("/spotify/listened_to?").await?;
    let songs = count("/spotify/songs_per?timeSplit=all&").await?;
    assert_eq!(listened["count"], songs[0]["count"]);

    let empty = server
        .get("/spotify/top/songs?start=2000&nb=10")
        .send()
        .await?;
    assert_eq!(empty.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}
