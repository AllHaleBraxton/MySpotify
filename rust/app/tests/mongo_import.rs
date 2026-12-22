//! The MongoDB import against real MongoDB and PostgreSQL servers.
#![cfg(feature = "ssr")]

mod common;

use std::sync::Mutex;

use app::server::{
    db::{catalog, listening, plays, repair, users},
    mongo_import::{self, ImportError, Progress},
};
use common::{TestResult, load_dataset, mark_migrated, mongo, time};
use mongodb::bson::{DateTime as BsonDateTime, Document, doc, oid::ObjectId};
use shared::{
    stats::ItemKind,
    user::{DarkMode, Metric, SettingsUpdate},
};
use sqlx::PgPool;

/// Every row of every table that an import writes.
async fn snapshot(pool: &PgPool) -> TestResult<Vec<String>> {
    let mut rows = Vec::new();
    for table in [
        "users",
        "user_blacklisted_artists",
        "artists",
        "albums",
        "album_artists",
        "tracks",
        "track_artists",
        "plays",
    ] {
        let query = format!("SELECT '{table}' || row_to_json(t)::text FROM {table} t ORDER BY 1");
        let table: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .fetch_all(pool)
            .await?;
        rows.extend(table);
    }
    Ok(rows)
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn importing_again_changes_nothing(pool: PgPool) -> TestResult {
    let source = mongo().await?;
    load_dataset(&source).await?;

    let seen = Mutex::new(Vec::new());
    let first = mongo_import::run(&source, &pool, |progress| {
        if let Ok(mut seen) = seen.lock() {
            seen.push(progress);
        }
    })
    .await?;
    assert_eq!(first.new_plays, 2101);
    assert_eq!((first.new_users, first.new_artists), (2, 14));
    assert_eq!(
        (first.new_albums, first.new_tracks, first.skipped),
        (22, 60, 0)
    );
    let total = 2 + 14 + 22 + 60 + 2101;
    let last = seen.lock().ok().and_then(|seen| seen.last().copied());
    assert_eq!(
        last,
        Some(Progress {
            current: total,
            total
        })
    );

    let before = snapshot(&pool).await?;
    let second = mongo_import::run(&source, &pool, |_| ()).await?;
    assert_eq!(second, mongo_import::Report::default());
    assert_eq!(snapshot(&pool).await?, before);

    source.drop().await?;
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn copies_users_with_settings_and_tokens(pool: PgPool) -> TestResult {
    let source = mongo().await?;
    load_dataset(&source).await?;
    mongo_import::run(&source, &pool, |_| ()).await?;
    source.drop().await?;

    let id = users::id_by_spotify_id(&pool, "spotify-user-1")
        .await?
        .ok_or("not imported")?;
    let user = users::get(&pool, id).await?.ok_or("not imported")?;
    assert_eq!((user.username.as_str(), user.admin), ("user1", true));
    assert_eq!(
        user.public_token.as_deref(),
        Some("11111111-2222-4333-8444-555555555555")
    );
    assert_eq!(user.settings.dark_mode, DarkMode::Dark);
    assert_eq!(user.settings.date_format, "en-GB");
    assert_eq!(user.settings.timezone, None);
    assert_eq!(user.settings.blacklisted_artists, ["artist3"]);
    let first_play = listening::first_and_last(&pool, id, ItemKind::Artist, "Brtist4").await?;
    assert!(user.first_listened_at <= first_play.map(|ends| ends.first.play.played_at));

    let tokens = users::tokens(&pool, id).await?.ok_or("not imported")?;
    assert_eq!(tokens.access_token.as_deref(), Some("access-1"));
    assert_eq!(tokens.refresh_token.as_deref(), Some("refresh-1"));
    assert_eq!(tokens.expires_at.timestamp_millis(), 1_735_000_000_000);
    let polled_at = users::last_polled_at(&pool, id)
        .await?
        .ok_or("not imported")?;
    assert_eq!(polled_at.timestamp_millis(), 1_738_000_000_000);

    let id = users::id_by_spotify_id(&pool, "spotify-user-2")
        .await?
        .ok_or("not imported")?;
    let settings = users::get(&pool, id).await?.ok_or("not imported")?.settings;
    assert_eq!(settings.timezone.as_deref(), Some("America/New_York"));
    assert_eq!(
        (settings.metric_used, settings.nb_elements),
        (Metric::Duration, 5)
    );
    Ok(())
}

/// The admin has to log in before starting an import, so they exist already.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn completes_an_existing_user_only_once(pool: PgPool) -> TestResult {
    let source = mongo().await?;
    load_dataset(&source).await?;
    let id = users::create(&pool, "new name", "spotify-user-2").await?;
    users::set_tokens(
        &pool,
        id,
        "new access",
        Some("new refresh"),
        time("2030-01-01T00:00:00Z")?,
    )
    .await?;

    let report = mongo_import::run(&source, &pool, |_| ()).await?;
    assert_eq!(report.new_users, 1);
    let user = users::get(&pool, id).await?.ok_or("user is gone")?;
    assert_eq!((user.username.as_str(), user.admin), ("new name", true));
    assert_eq!(user.settings.metric_used, Metric::Duration);
    assert!(user.first_listened_at.is_some());
    let tokens = users::tokens(&pool, id).await?.ok_or("user is gone")?;
    assert_eq!(tokens.access_token.as_deref(), Some("new access"));

    let update = SettingsUpdate {
        metric_used: Some(Metric::Number),
        ..Default::default()
    };
    users::update_settings(&pool, id, &update).await?;
    mongo_import::run(&source, &pool, |_| ()).await?;
    let user = users::get(&pool, id).await?.ok_or("user is gone")?;
    assert_eq!(user.settings.metric_used, Metric::Number);

    source.drop().await?;
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn survives_incomplete_documents(pool: PgPool) -> TestResult {
    let source = mongo().await?;
    mark_migrated(&source).await?;
    let (owner, nobody) = (ObjectId::new(), ObjectId::new());
    let users_collection = source.collection::<Document>("users");
    users_collection
        .insert_one(doc! {
            "_id": owner, "username": "minimal", "spotifyId": "minimal", "accessToken": "",
            "settings": { "timezone": "Not/AZone", "nbElements": 500.0, "metricUsed": "loudness" },
        })
        .await?;
    users_collection
        .insert_one(doc! { "username": "no spotify id" })
        .await?;
    source
        .collection("artists")
        .insert_one(doc! { "id": "a", "name": "nul\0byte" })
        .await?;
    source
        .collection("tracks")
        .insert_many([
            doc! { "id": "t", "name": "T", "album": "missing", "artists": ["a"], "duration_ms": 5.0 },
            doc! { "name": "no id" },
        ])
        .await?;
    let at = BsonDateTime::from_millis(1_700_000_000_123);
    let play = |owner: ObjectId, id: &str| doc! { "owner": owner, "id": id, "played_at": at };
    source
        .collection("infos")
        .insert_many([
            play(owner, "t"),
            // MongoDB allowed the same play twice.
            play(owner, "t"),
            play(owner, "unknown track"),
            play(nobody, "t"),
            doc! { "owner": owner, "id": "t" },
        ])
        .await?;

    let report = mongo_import::run(&source, &pool, |_| ()).await?;
    source.drop().await?;
    // The user without Spotify id, the track without id, and two plays.
    assert_eq!(
        (report.new_users, report.new_plays, report.skipped),
        (1, 2, 4)
    );

    let id = users::id_by_spotify_id(&pool, "minimal")
        .await?
        .ok_or("not imported")?;
    let settings = users::get(&pool, id).await?.ok_or("not imported")?.settings;
    assert_eq!((settings.timezone, settings.nb_elements), (None, 50));
    assert_eq!(settings.metric_used, Metric::Number);
    assert_eq!(
        users::tokens(&pool, id)
            .await?
            .and_then(|tokens| tokens.access_token),
        None
    );

    // The play had no album or artists: they come from the track.
    let history = plays::history(&pool, id, None, 0, 10).await?;
    let [entry] = history.as_slice() else {
        return Err("expected one play".into());
    };
    assert_eq!(entry.play.played_at.timestamp_millis(), 1_700_000_000_123);
    assert_eq!(entry.play.album_id.as_deref(), Some("missing"));
    assert_eq!(
        (entry.play.artist_ids.as_slice(), entry.play.duration_ms),
        (&["a".to_owned()][..], 5)
    );
    let artists = catalog::artists(&pool, &["a".to_owned()]).await?;
    assert_eq!(
        artists.get("a").map(|artist| artist.name.as_str()),
        Some("nulbyte")
    );
    assert_eq!(repair::missing_tracks(&pool).await?, ["unknown track"]);
    assert_eq!(repair::missing_albums(&pool).await?, ["missing"]);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn refuses_other_and_outdated_databases(pool: PgPool) -> TestResult {
    let source = mongo().await?;
    let result = mongo_import::run(&source, &pool, |_| ()).await;
    assert!(
        matches!(result, Err(ImportError::NotYourSpotify)),
        "{result:?}"
    );

    let state = doc! { "lastRun": "1645792294981-darkmode.js" };
    source.collection("migrations").insert_one(state).await?;
    let result = mongo_import::run(&source, &pool, |_| ()).await;
    assert!(
        matches!(result, Err(ImportError::OutdatedSource)),
        "{result:?}"
    );
    source.drop().await?;

    let error = mongo_import::connect("mongodb://user:secret@@bad")
        .await
        .err()
        .ok_or("accepted")?;
    assert!(matches!(error, ImportError::InvalidConnectionString));
    assert!(!format!("{error} {error:?}").contains("secret"));
    Ok(())
}
