//! The import from backups and running databases of MongoDB, against real servers.
#![cfg(feature = "ssr")]

mod common;

use std::sync::Mutex;

use app::server::{
    db::{catalog, listening, plays, repair, users},
    mongo_archive::ArchiveError,
    mongo_import::{self, ImportError, Progress},
    mongo_source::Source,
};
use bson::{DateTime as BsonDateTime, doc, oid::ObjectId};
use common::{
    TestResult,
    backup::{Backup, OpenBackup},
    time,
};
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
    let source = Backup::of_dataset()?.open().await?;

    let seen = Mutex::new(Vec::new());
    let first = mongo_import::run(&source.source, &pool, None, |progress| {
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
    let second = mongo_import::run(&source.source, &pool, None, |_| ()).await?;
    assert_eq!(second, mongo_import::Report::default());
    assert_eq!(snapshot(&pool).await?, before);

    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn copies_users_with_settings_and_tokens(pool: PgPool) -> TestResult {
    let source = Backup::of_dataset()?.open().await?;
    mongo_import::run(&source.source, &pool, None, |_| ()).await?;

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
    let source = Backup::of_dataset()?.open().await?;
    let id = users::create(&pool, "new name", "spotify-user-2").await?;
    users::set_tokens(
        &pool,
        id,
        "new access",
        Some("new refresh"),
        time("2030-01-01T00:00:00Z")?,
    )
    .await?;

    let report = mongo_import::run(&source.source, &pool, None, |_| ()).await?;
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
    mongo_import::run(&source.source, &pool, None, |_| ()).await?;
    let user = users::get(&pool, id).await?.ok_or("user is gone")?;
    assert_eq!(user.settings.metric_used, Metric::Number);

    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn survives_incomplete_documents(pool: PgPool) -> TestResult {
    let (owner, nobody) = (ObjectId::new(), ObjectId::new());
    let at = BsonDateTime::from_millis(1_700_000_000_123);
    let play = |owner: ObjectId, id: &str| doc! { "owner": owner, "id": id, "played_at": at };
    let source = Backup::new()
        .with(
            "users",
            vec![
                doc! {
                    "_id": owner, "username": "minimal", "spotifyId": "minimal", "accessToken": "",
                    "settings": { "timezone": "Not/AZone", "nbElements": 500.0, "metricUsed": "loudness" },
                },
                doc! { "username": "no spotify id" },
            ],
        )
        .with("artists", vec![doc! { "id": "a", "name": "nul\0byte" }])
        .with(
            "tracks",
            vec![
                doc! { "id": "t", "name": "T", "album": "missing", "artists": ["a"], "duration_ms": 5.0 },
                doc! { "name": "no id" },
            ],
        )
        .with("infos", vec![
            play(owner, "t"),
            // MongoDB allowed the same play twice.
            play(owner, "t"),
            play(owner, "unknown track"),
            play(nobody, "t"),
            doc! { "owner": owner, "id": "t" },
        ])
        .migrated()
        .open()
        .await?;

    let report = mongo_import::run(&source.source, &pool, None, |_| ()).await?;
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
    let state = doc! { "lastRun": "1645792294981-darkmode.js" };
    let other = Backup::new().with("cats", vec![doc! { "name": "Tom" }]);
    let old = Backup::new().with("migrations", vec![state]);
    let (other_file, old_file) = (other.open().await?, old.open().await?);
    let (other_database, old_database) = (other.store().await?, old.store().await?);
    for source in [
        &other_file.source,
        &Source::Database(other_database.clone()),
    ] {
        let result = mongo_import::run(source, &pool, None, |_| ()).await;
        assert!(
            matches!(result, Err(ImportError::NotYourSpotify)),
            "{result:?}"
        );
    }
    for source in [&old_file.source, &Source::Database(old_database.clone())] {
        let result = mongo_import::run(source, &pool, None, |_| ()).await;
        assert!(
            matches!(result, Err(ImportError::OutdatedSource)),
            "{result:?}"
        );
    }
    other_database.drop().await?;
    old_database.drop().await?;

    let error = Source::connect("mongodb://user:secret@@bad")
        .await
        .err()
        .ok_or("accepted")?;
    assert!(matches!(error, ImportError::InvalidConnectionString));
    assert!(!format!("{error} {error:?}").contains("secret"));
    Ok(())
}

async fn all(source: &Source, collection: &str) -> TestResult<usize> {
    let mut batches = source.read(collection, 7).await?;
    let mut found = 0;
    while let Some(batch) = batches.next().await? {
        assert!(batch.len() <= 7);
        found += batch.len();
    }
    Ok(found)
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn databases_and_backups_bring_in_the_same(pool: PgPool) -> TestResult {
    let backup = Backup::of_dataset()?;
    let database = backup.store().await?;
    let source = Source::Database(database.clone());
    let report = mongo_import::run(&source, &pool, None, |_| ()).await?;
    assert_eq!(
        (report.new_users, report.new_plays, report.skipped),
        (2, 2101, 0)
    );
    let before = snapshot(&pool).await?;
    let report = mongo_import::run(&backup.open().await?.source, &pool, None, |_| ()).await?;
    assert_eq!(report, mongo_import::Report::default());
    assert_eq!(snapshot(&pool).await?, before);
    database.drop().await?;
    Ok(())
}

#[tokio::test]
async fn reads_backups_with_and_without_compression() -> TestResult {
    let mut backup = Backup::of_dataset()?.with("empty", Vec::new());
    // Another name is fine too.
    backup.database = "music";
    for bytes in [backup.bytes()?, backup.compressed()?] {
        let source = OpenBackup::of(&bytes).await?;
        for (collection, count) in [("infos", 2101), ("users", 2), ("empty", 0), ("none", 0)] {
            assert_eq!(source.source.count(collection).await?, count as u64);
            assert_eq!(all(&source.source, collection).await?, count);
        }
        source.source.check().await?;
    }
    Ok(())
}

#[tokio::test]
async fn refuses_files_that_are_not_complete_backups() -> TestResult {
    let refused = async |bytes: &[u8]| -> bool {
        let Err(error) = OpenBackup::of(bytes).await else {
            return false;
        };
        matches!(error.downcast_ref(), Some(ArchiveError::Damaged))
    };
    let (plain, compressed) = {
        let backup = Backup::of_dataset()?;
        (backup.bytes()?, backup.compressed()?)
    };
    assert!(!refused(&plain).await);
    for bytes in [&plain, &compressed] {
        // Cut off anywhere, also between two documents
        for step in 0..40 {
            let end = bytes.len() * step / 40;
            assert!(refused(&bytes[..end]).await, "cut off at {end}");
        }
        assert!(refused(&bytes[..bytes.len() - 1]).await);
    }
    // The last blocks are the ends of collections: without them it looks whole.
    let marker = [0xff; 4];
    let last_block = plain[..plain.len() - 4]
        .windows(4)
        .rposition(|bytes| bytes == marker)
        .ok_or("no blocks")?;
    assert!(refused(&plain[..last_block + 4]).await);

    let mut huge = plain[..4].to_vec();
    huge.extend(i32::MAX.to_le_bytes());
    assert!(refused(&huge).await);
    assert!(refused(b"[]").await);
    assert!(refused(b"\x1f\x8b not gzip").await);
    Ok(())
}
