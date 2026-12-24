//! The poller, both importers and the repair at the start.
#![cfg(feature = "ssr")]

mod common;

use app::{
    api::{
        ApiError,
        admin::DeleteAccount,
        imports::{ImportFromMongodb, Imports, RemoveImport, RetryImport},
    },
    server::{
        db::{catalog, import_jobs, plays, users},
        jobs::{poller, startup},
    },
};
use chrono::{DateTime, Duration, Utc};
use common::{
    TestResult,
    backup::Backup,
    server::Server,
    spotify::{self, Answer},
};
use reqwest::StatusCode;
use serde_json::{Value, json};
use shared::import::{ImportKind, ImportStatus, UnknownAccounts};
use sqlx::PgPool;
use uuid::Uuid;

/// Tracks and times, oldest first.
async fn played(pool: &PgPool, user: Uuid) -> TestResult<Vec<(String, DateTime<Utc>)>> {
    let mut entries = Vec::new();
    for entry in plays::history(pool, user, None, 0, 1000).await? {
        entries.insert(0, (entry.play.track_id, entry.play.played_at));
    }
    Ok(entries)
}

async fn played_ids(pool: &PgPool, user: Uuid) -> TestResult<Vec<String>> {
    Ok(played(pool, user)
        .await?
        .into_iter()
        .map(|(id, _)| id)
        .collect())
}

fn recently_played(items: &[(&str, DateTime<Utc>)]) -> Answer {
    let items: Vec<_> = items
        .iter()
        .map(|(id, at)| json!({ "track": spotify::track(id), "played_at": at }))
        .collect();
    Answer::new(200, json!({ "items": items, "next": null }))
}

const RECENT: &str = "GET /v1/me/player/recently-played";

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn polls_new_plays(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let now = Utc::now();
    let ago = |seconds| now - Duration::seconds(seconds);
    server.spotify.plan(
        RECENT,
        recently_played(&[("atrack1", ago(600)), ("btrack1", ago(300))]),
    );
    assert_eq!(poller::poll_user(&server.state, ann.id).await?, 2);
    assert_eq!(played_ids(&pool, ann.id).await?, ["atrack1", "btrack1"]);
    // Albums and artists come along.
    let artists = catalog::artists(&pool, &["aartist".to_owned()]).await?;
    assert_eq!(artists["aartist"].name, "Name of aartist");
    let albums = catalog::albums(&pool, &["balbum".to_owned()]).await?;
    assert_eq!(albums["balbum"].images.len(), 1);
    // The track itself was in the answer already.
    assert!(server.spotify.requests("GET /v1/tracks/atrack1").is_empty());

    // The same plays again, one with another time, and a new one.
    let polled = users::last_polled_at(&pool, ann.id)
        .await?
        .ok_or("no user")?;
    let again = [
        ("atrack1", ago(600)),
        ("btrack1", ago(290)),
        ("btrack1", ago(60)),
    ];
    server.spotify.plan(RECENT, recently_played(&again));
    assert_eq!(poller::poll_user(&server.state, ann.id).await?, 1);
    assert_eq!(played_ids(&pool, ann.id).await?.len(), 3);
    let after = (polled - Duration::hours(2)).timestamp_millis();
    let requests = server.spotify.requests(RECENT);
    assert!(requests[1].query.contains(&format!("after={after}")));
    Ok(())
}

// Spotify remembers only 50 plays, so a pause of hours could lose some.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn stores_plays_while_artists_cannot_be_fetched(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let blocked = |seconds| Answer {
        status: 429,
        retry_after: Some(seconds),
        body: json!({ "error": { "reason": "QUOTA_EXCEEDED" } }),
    };
    let artists = async || -> TestResult<i64> {
        let count = sqlx::query_scalar("SELECT count(*) FROM artists");
        Ok(count.fetch_one(&pool).await?)
    };
    server
        .spotify
        .plan(RECENT, recently_played(&[("atrack1", Utc::now())]));
    server.spotify.plan("GET /v1/artists/aartist", blocked("2"));
    assert_eq!(poller::poll_user(&server.state, ann.id).await?, 1);
    assert_eq!(played_ids(&pool, ann.id).await?, ["atrack1"]);
    assert_eq!(artists().await?, 0);

    // Nothing is asked during the pause.
    let before = server.spotify.routes().len();
    startup::complete_data(&server.state).await;
    assert_eq!(server.spotify.routes().len(), before);
    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
    startup::complete_data(&server.state).await;
    assert_eq!(artists().await?, 1);
    // And nothing once all is there.
    let after = server.spotify.routes().len();
    startup::complete_data(&server.state).await;
    assert_eq!(server.spotify.routes().len(), after);
    Ok(())
}

// Bug: the original also stored both, until its next start.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn counts_a_play_once_that_spotify_reports_twice(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let now = Utc::now();
    let ago = |seconds| now - Duration::seconds(seconds);
    let plays = [
        ("atrack1", ago(300)),
        ("btrack1", ago(299)),
        ("atrack1", ago(290)),
        ("atrack1", ago(60)),
    ];
    server.spotify.plan(RECENT, recently_played(&plays));
    assert_eq!(poller::poll_user(&server.state, ann.id).await?, 3);
    assert_eq!(
        played_ids(&pool, ann.id).await?,
        ["atrack1", "btrack1", "atrack1"]
    );
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn one_failed_poll_does_not_hold_up_others(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let bob = server.user("bob").await?;
    let before = users::last_polled_at(&pool, ann.id).await?;
    server.spotify.plan(RECENT, Answer::new(500, json!({})));
    server
        .spotify
        .plan(RECENT, recently_played(&[("atrack1", Utc::now())]));
    poller::poll_everyone(&server.state).await;
    assert_eq!(played_ids(&pool, ann.id).await?.len(), 0);
    assert_eq!(played_ids(&pool, bob.id).await?.len(), 1);
    // So the next poll asks for the same time again.
    assert_eq!(users::last_polled_at(&pool, ann.id).await?, before);
    Ok(())
}

fn full_history(plays: &[(&str, &str)]) -> String {
    let items: Vec<_> = plays
        .iter()
        .map(|(id, at)| {
            json!({
                "ts": at,
                "ms_played": 60_000,
                "spotify_track_uri": format!("spotify:track:{id}"),
                "master_metadata_track_name": "Name",
                "master_metadata_album_artist_name": "Artist",
            })
        })
        .collect();
    Value::from(items).to_string()
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn imports_the_extended_history(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let first = full_history(&[
        ("atrack1", "2020-01-01T10:00:00Z"),
        // The same play, timed differently
        ("atrack1", "2020-01-01T10:00:40Z"),
        // Another track in the same minute: the original lost it.
        ("btrack1", "2020-01-01T10:00:50Z"),
    ]);
    let second = full_history(&[("atrack1", "2020-01-02T10:00:00Z")]);
    let response = ann.upload("full-privacy", &[&first, &second]).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await?,
        json!({ "code": "IMPORT_STARTED" })
    );
    let job = ann.finished_import().await?;
    assert_eq!(
        (job.status, job.kind, job.current, job.total),
        (ImportStatus::Success, ImportKind::FullPrivacy, 4, 4)
    );
    let ids = ["atrack1", "btrack1", "atrack1"];
    assert_eq!(played_ids(&pool, ann.id).await?, ids);
    // Asked once, although played twice
    assert_eq!(server.spotify.requests("GET /v1/tracks/atrack1").len(), 1);
    let user = users::get(&pool, ann.id).await?.ok_or("no user")?;
    let first_listen = common::time("2020-01-01T10:00:00Z")?;
    assert_eq!(user.first_listened_at, Some(first_listen));
    assert!(server.uploaded_files()?.is_empty());

    // Importing the same file again changes nothing.
    ann.upload("full-privacy", &[&first]).await?;
    ann.finished_import().await?;
    assert_eq!(played_ids(&pool, ann.id).await?, ids);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn imports_account_data_through_the_search(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let nothing = || Answer::new(200, json!({ "tracks": { "items": [], "next": null } }));
    server.spotify.plan("GET /v1/search", nothing());
    let file = json!([
        { "endTime": "2021-03-04 17:05", "artistName": "Beyoncé", "trackName": "Halo (Live)", "msPlayed": 60_000 },
        { "endTime": "2021-03-04 18:05", "artistName": "Beyoncé", "trackName": "Halo (Live)", "msPlayed": 60_000 },
        { "endTime": "2021-03-04 19:05", "artistName": "Beyoncé", "trackName": "Skipped", "msPlayed": 1_000 },
    ]);
    ann.upload("privacy", &[&file.to_string()]).await?;
    assert_eq!(ann.finished_import().await?.status, ImportStatus::Success);
    assert_eq!(
        played_ids(&pool, ann.id).await?,
        ["foundtrack1", "foundtrack1"]
    );
    let searches = server.spotify.requests("GET /v1/search");
    let queries: Vec<_> = searches
        .iter()
        .map(|search| search.query.as_str())
        .collect();
    assert_eq!(
        queries,
        [
            "q=track%3AHalo+%28Live%29+artist%3ABeyonce&type=track&limit=10",
            "q=track%3AHalo++artist%3ABeyonce&type=track&limit=10",
        ]
    );
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn imports_skip_names_that_spotify_refuses(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let item = |name: String| json!({ "endTime": "2021-03-04 17:05", "artistName": "A", "trackName": name, "msPlayed": 60_000 });
    let refuse = |times| {
        for _ in 0..times {
            let answer = Answer::new(400, json!({ "error": { "message": "Bad request" } }));
            server.spotify.plan("GET /v1/search", answer);
        }
    };
    refuse(1);
    let file = json!([item("Odd".to_owned()), item("Usual".to_owned())]);
    ann.upload("privacy", &[&file.to_string()]).await?;
    assert_eq!(ann.finished_import().await?.status, ImportStatus::Success);
    assert_eq!(played_ids(&pool, ann.id).await?, ["foundtrack1"]);

    // When nothing can be found, the names are not the reason.
    refuse(21);
    let file: Vec<_> = (0..30)
        .map(|number| item(format!("Song {number}")))
        .collect();
    ann.upload("privacy", &[&json!(file).to_string()]).await?;
    assert_eq!(ann.finished_import().await?.status, ImportStatus::Failure);
    Ok(())
}

// Bug: imports of the original ignored the blacklist.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn imports_respect_the_blacklist(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let mut conn = pool.acquire().await?;
    catalog::insert_artists(&mut conn, &[common::artist("aartist")]).await?;
    users::blacklist_artist(&mut conn, ann.id, "aartist").await?;
    let file = full_history(&[
        ("atrack1", "2020-01-01T10:00:00Z"),
        ("btrack1", "2020-01-01T11:00:00Z"),
    ]);
    ann.upload("full-privacy", &[&file]).await?;
    ann.finished_import().await?;
    assert_eq!(played_ids(&pool, ann.id).await?, ["btrack1"]);

    // Kept, but hidden until the artist is allowed again
    users::unblacklist_artist(&mut conn, ann.id, "aartist").await?;
    assert_eq!(played_ids(&pool, ann.id).await?, ["atrack1", "btrack1"]);
    Ok(())
}

// Bug: the original left files behind, and lost them when it restarted.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn failed_imports_can_be_resumed_or_removed(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let bob = server.user("bob").await?;
    // The 20 first plays are stored, the 21st fails.
    let plays: Vec<_> = (0..25)
        .map(|number| {
            (
                format!("atrack{number}"),
                format!("2020-01-01T{:02}:{:02}:00Z", number / 6, number % 6 * 10),
            )
        })
        .collect();
    let plays: Vec<_> = plays
        .iter()
        .map(|(id, at)| (id.as_str(), at.as_str()))
        .collect();
    let file = full_history(&plays);
    let refusal = || Answer::new(403, json!({}));
    server.spotify.plan("GET /v1/tracks/atrack20", refusal());
    ann.upload("full-privacy", &[&file]).await?;
    let job = ann.finished_import().await?;
    assert_eq!((job.status, job.current), (ImportStatus::Failure, 20));
    assert_eq!(server.uploaded_files()?.len(), 1);
    assert_eq!(played_ids(&pool, ann.id).await?.len(), 20);

    // Not by someone else
    let (retry, remove) = (
        RetryImport { job_id: job.id },
        RemoveImport { job_id: job.id },
    );
    assert_eq!(bob.call(retry.clone()).await?.1, Err(ApiError::NotFound));
    assert_eq!(bob.call(remove.clone()).await?.1, Err(ApiError::NotFound));

    ann.ask(retry.clone()).await?;
    let job = ann.finished_import().await?;
    assert_eq!((job.status, job.current), (ImportStatus::Success, 25));
    assert_eq!(played_ids(&pool, ann.id).await?.len(), 25);
    assert_eq!(server.spotify.requests("GET /v1/tracks/atrack3").len(), 1);
    assert!(server.uploaded_files()?.is_empty());
    assert_eq!(ann.call(retry).await?.1, Err(ApiError::Malformed));

    // Removing deletes the file.
    server.spotify.plan("GET /v1/tracks/ctrack1", refusal());
    let file = full_history(&[("ctrack1", "2020-01-03T10:00:00Z")]);
    ann.upload("full-privacy", &[&file]).await?;
    let job_id = ann.finished_import().await?.id;
    assert_eq!(server.uploaded_files()?.len(), 1);
    ann.ask(RemoveImport { job_id }).await?;
    assert!(server.uploaded_files()?.is_empty());
    assert_eq!(
        ann.finished_import().await?.status,
        ImportStatus::FailureRemoved
    );
    assert_eq!(
        ann.call(RetryImport { job_id }).await?.1,
        Err(ApiError::Malformed)
    );

    // So does deleting the account.
    server.spotify.plan("GET /v1/tracks/ctrack1", refusal());
    bob.upload("full-privacy", &[&file]).await?;
    bob.finished_import().await?;
    assert_eq!(server.uploaded_files()?.len(), 1);
    ann.ask(DeleteAccount { user_id: bob.id }).await?;
    assert!(server.uploaded_files()?.is_empty());
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn refused_uploads_leave_nothing_behind(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let valid = full_history(&[("atrack1", "2020-01-01T10:00:00Z")]);
    let code = async |files: &[&str]| -> TestResult<(StatusCode, Value)> {
        let response = ann.upload("full-privacy", files).await?;
        Ok((response.status(), response.json().await?))
    };
    let unreadable = json!({ "type": "MALFORMED", "code": "IMPORT_INIT_FAILED" });
    let refused = (StatusCode::BAD_REQUEST, unreadable);
    assert_eq!(code(&[&valid, "not json"]).await?, refused);
    let malformed = (StatusCode::BAD_REQUEST, json!({ "type": "MALFORMED" }));
    assert_eq!(code(&[]).await?, malformed);
    assert_eq!(code(&vec!["[]"; 51]).await?, malformed);
    assert_eq!(code(&[&"x".repeat(20 * 1024 * 1024 + 1)]).await?, malformed);

    // Only one import at a time
    let running = import_jobs::create(&pool, ann.id, ImportKind::Privacy, 1, &[]).await?;
    let (status, body) = code(&[&valid]).await?;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::CONFLICT, &json!("ALREADY_IMPORTING"))
    );
    let running = running.ok_or("no job")?;
    import_jobs::change_status(
        &pool,
        running,
        ImportStatus::Progress,
        ImportStatus::Failure,
    )
    .await?;

    // Cut off in the middle
    let cut_off = server
        .post("/import/full-privacy")
        .header("cookie", &ann.cookie)
        .header("content-type", "multipart/form-data; boundary=x")
        .body("--x\r\nContent-Disposition: form-data; name=\"imports\"; filename=\"a\"\r\n\r\n[")
        .send()
        .await?;
    assert_eq!(cut_off.status(), StatusCode::BAD_REQUEST);
    assert!(server.uploaded_files()?.is_empty());
    assert!(server.spotify.routes().is_empty());
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn imports_mongodb_backups_in_the_background(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let code = async |file: &[u8]| -> TestResult<(StatusCode, Value)> {
        let response = ann.upload("mongodb?unknown=create", &[file]).await?;
        let status = response.status();
        let body: Value = response.json().await?;
        Ok((status, body["code"].clone()))
    };

    // Problems show at once, without a job.
    let other = Backup::new().with("cats", Vec::new()).compressed()?;
    let state = bson::doc! { "lastRun": "1645792294981-darkmode.js" };
    let old = Backup::new().with("migrations", vec![state]).bytes()?;
    for (file, expected) in [
        (&b"[]"[..], "BACKUP_UNREADABLE"),
        (other.as_slice(), "BACKUP_NOT_YOUR_SPOTIFY"),
        (old.as_slice(), "BACKUP_OUTDATED"),
    ] {
        assert_eq!(
            code(file).await?,
            (StatusCode::BAD_REQUEST, json!(expected))
        );
    }
    assert!(ann.ask(Imports {}).await?.is_empty());
    assert!(server.uploaded_files()?.is_empty());

    let backup = Backup::of_dataset()?.compressed()?;
    let two = ann
        .upload("mongodb?unknown=create", &[&backup, &backup])
        .await?;
    assert_eq!(two.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        code(&backup).await?,
        (StatusCode::OK, json!("IMPORT_STARTED"))
    );
    let job = ann.finished_import().await?;
    assert_eq!(
        (job.kind, job.status),
        (ImportKind::MongoDb, ImportStatus::Success)
    );
    assert_eq!((job.current, job.total), (2199, 2199));
    assert_eq!(users::accounts(&pool).await?.len(), 3);
    // It contained the tokens of all users.
    assert!(server.uploaded_files()?.is_empty());
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn imports_from_mongodb_in_the_background(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let source = Backup::new().with("cats", vec![bson::doc! { "name": "Tom" }]);
    let source = source.store().await?;
    let base = std::env::var("MONGO_TEST_URL")?;
    let url = format!("{}/{}", base.trim_end_matches('/'), source.name());
    let import = |url: &str| ImportFromMongodb {
        connection_string: url.to_owned(),
        unknown: UnknownAccounts::Create,
    };

    // Problems show at once, without a job.
    for (url, error) in [
        ("not a url", ApiError::InvalidMongoConnection),
        (url.as_str(), ApiError::NotYourSpotify),
    ] {
        assert_eq!(ann.call(import(url)).await?.1, Err(error));
    }
    assert!(ann.ask(Imports {}).await?.is_empty());

    source.drop().await?;
    let source = Backup::of_dataset()?.store().await?;
    let url = format!("{}/{}", base.trim_end_matches('/'), source.name());
    let job_id = ann.ask(import(&url)).await?;
    let job = ann.finished_import().await?;
    source.drop().await?;
    assert_eq!(
        (job.id, job.kind, job.status),
        (job_id, ImportKind::MongoDb, ImportStatus::Success)
    );
    assert!(job.total > 2000);
    assert_eq!(job.current, job.total);
    assert_eq!(users::accounts(&pool).await?.len(), 3);

    // The connection string is nowhere in the database.
    let stored = sqlx::query_scalar("SELECT row_to_json(j)::text FROM import_jobs j")
        .fetch_all(&pool)
        .await?;
    let stored: Vec<String> = stored;
    assert!(!stored.is_empty());
    assert!(stored.iter().all(|job| !job.contains("mongodb://")));

    // So it cannot be retried.
    let failed = import_jobs::create(&pool, ann.id, ImportKind::MongoDb, 0, &[]).await?;
    startup::prepare(&server.state).await?;
    let job = ann.finished_import().await?;
    assert_eq!((Some(job.id), job.has_files), (failed, false));
    let retry = RetryImport { job_id: job.id };
    assert_eq!(ann.call(retry).await?.1, Err(ApiError::Malformed));
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn failed_backup_imports_can_be_retried(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let folder = &server.state.config.import_dir;
    std::fs::create_dir_all(folder)?;
    let interrupted = async |bytes: &[u8]| -> TestResult<Uuid> {
        let name = format!("{}.archive", Uuid::new_v4());
        std::fs::write(folder.join(&name), bytes)?;
        let job = import_jobs::create(&pool, ann.id, ImportKind::MongoDb, 0, &[name]).await?;
        let job = job.ok_or("no job")?;
        startup::prepare(&server.state).await?;
        Ok(job)
    };

    let job_id = interrupted(&Backup::of_dataset()?.compressed()?).await?;
    assert!(ann.finished_import().await?.has_files);
    // Someone who is no longer an admin may not bring in all users.
    sqlx::query("UPDATE users SET admin = false")
        .execute(&pool)
        .await?;
    let retry = RetryImport { job_id };
    assert_eq!(ann.call(retry.clone()).await?.1, Err(ApiError::NotAdmin));
    sqlx::query("UPDATE users SET admin = true")
        .execute(&pool)
        .await?;
    // Nothing was chosen for unknown accounts.
    let refused = ann.call(retry.clone()).await?.1;
    assert_eq!(refused, Err(ApiError::UnknownAccount));
    import_jobs::remember_choice(&pool, job_id, UnknownAccounts::Create).await?;
    ann.ask(retry).await?;
    let job = ann.finished_import().await?;
    assert_eq!((job.id, job.status), (job_id, ImportStatus::Success));
    assert_eq!((job.current, job.total), (2199, 2199));
    assert!(server.uploaded_files()?.is_empty());

    let job_id = interrupted(b"damaged").await?;
    let retry = RetryImport { job_id };
    assert_eq!(ann.call(retry).await?.1, Err(ApiError::UnreadableBackup));
    assert!(server.uploaded_files()?.is_empty());
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn repairs_data_at_the_start(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let interrupted = import_jobs::create(&pool, ann.id, ImportKind::Privacy, 1, &[]).await?;
    startup::prepare(&server.state).await?;
    let jobs = import_jobs::list(&pool, ann.id).await?;
    assert_eq!(jobs[0].id, interrupted.ok_or("no job")?);
    assert_eq!(jobs[0].status, ImportStatus::Failure);

    // Plays of a track that is not stored, one of them twice
    let at = common::time("2024-01-01T00:00:00Z")?;
    let mut lost = common::play(ann.id, &common::track("atrack1", "x", &["x"]), at);
    (lost.album_id, lost.primary_artist_id) = (None, None);
    lost.artist_ids.clear();
    let mut repeated = lost.clone();
    repeated.played_at = at + Duration::seconds(20);
    let mut conn = pool.acquire().await?;
    plays::insert(&mut conn, &[lost, repeated]).await?;
    // The tests share a few connections, so none is held while others are needed.
    drop(conn);

    // The login of the admin has ended, the one of Bob works.
    server.user("bob").await?;
    let tokens = users::tokens(&pool, ann.id).await?.ok_or("no user")?;
    let refresh_token = tokens.refresh_token.ok_or("no token")?;
    users::forget_tokens(&pool, ann.id, &refresh_token).await?;

    // A passing problem does not matter.
    server
        .spotify
        .plan("GET /v1/albums/aalbum", Answer::new(503, json!({})));
    startup::repair(&server.state).await?;
    let history = plays::history(&pool, ann.id, None, 0, 10).await?;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].play.album_id.as_deref(), Some("aalbum"));
    assert_eq!(history[0].details.track.name, "Name of atrack1");
    assert_eq!(history[0].details.artists[0].name, "Name of aartist");

    // Nothing is left to do.
    let requests = server.spotify.routes().len();
    startup::repair(&server.state).await?;
    assert_eq!(server.spotify.routes().len(), requests);
    Ok(())
}

/// Like after Spotify changed the id of a user.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn backups_can_go_into_the_admins_account(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let owner = bson::oid::ObjectId::new();
    let at = bson::DateTime::from_millis(1_700_000_000_000);
    let person =
        |id, spotify_id: &str| bson::doc! { "_id": id, "username": "old", "spotifyId": spotify_id };
    let backup = |people: Vec<bson::Document>| {
        Backup::new()
            .with("users", people)
            .with("artists", vec![bson::doc! { "id": "a", "name": "A" }])
            .with(
                "albums",
                vec![bson::doc! { "id": "b", "name": "B", "artists": ["a"] }],
            )
            .with(
                "tracks",
                vec![bson::doc! { "id": "t", "name": "T", "album": "b", "artists": ["a"] }],
            )
            .with(
                "infos",
                vec![bson::doc! { "owner": owner, "id": "t", "played_at": at }],
            )
            .migrated()
            .bytes()
    };
    let code = async |choice: &str, file: &[u8]| -> TestResult<Value> {
        let answer = ann.upload(&format!("mongodb{choice}"), &[file]).await?;
        let body: Value = answer.json().await?;
        Ok(body["code"].clone())
    };

    let one = backup(vec![person(owner, "former-id")])?;
    for choice in ["", "?unknown=refuse"] {
        assert_eq!(code(choice, &one).await?, "BACKUP_UNKNOWN_ACCOUNT");
    }
    // Which of them is the admin?
    let other = person(bson::oid::ObjectId::new(), "someone");
    let two = backup(vec![person(owner, "former-id"), other])?;
    assert_eq!(
        code("?unknown=mine", &two).await?,
        "BACKUP_SEVERAL_ACCOUNTS"
    );
    // The other one is certainly someone else.
    let own = users::get(&pool, ann.id).await?.ok_or("ann is gone")?;
    let own = person(bson::oid::ObjectId::new(), &own.spotify_id);
    let known = backup(vec![person(owner, "former-id"), own])?;
    assert_eq!(
        code("?unknown=mine", &known).await?,
        "BACKUP_SEVERAL_ACCOUNTS"
    );
    assert!(ann.ask(Imports {}).await?.is_empty());
    assert!(server.uploaded_files()?.is_empty());

    assert_eq!(code("?unknown=mine", &one).await?, "IMPORT_STARTED");
    assert_eq!(ann.finished_import().await?.status, ImportStatus::Success);
    assert_eq!(users::accounts(&pool).await?.len(), 1);
    let owners: Vec<Uuid> = sqlx::query_scalar("SELECT user_id FROM plays")
        .fetch_all(&pool)
        .await?;
    assert_eq!(owners, [ann.id]);
    assert_eq!(plays::history(&pool, ann.id, None, 0, 9).await?.len(), 1);
    Ok(())
}
