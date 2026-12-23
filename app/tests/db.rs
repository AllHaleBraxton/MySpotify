//! The database modules against a real PostgreSQL server. Statistics are
//! covered by `golden.rs`.
#![cfg(feature = "ssr")]

mod common;

use app::server::db::{
    affinity, catalog, import_jobs, instance,
    plays::{self, Poll},
    repair,
    stats::{self, Listener},
    users::{self, Merge},
};
use chrono::Duration;
use common::{TestResult, album, artist, play, small_catalog, time, track, user};
use shared::{
    import::{ImportKind, ImportStatus},
    stats::{AffinityMode, Interval, ItemKind, TimeSplit},
    user::{DarkMode, GlobalPreferencesUpdate, SettingsUpdate},
};
use sqlx::PgPool;

fn year_2024() -> TestResult<Interval> {
    Ok(Interval {
        start: time("2024-01-01T00:00:00Z")?,
        end: time("2025-01-01T00:00:00Z")?,
    })
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn a_play_is_stored_once(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let [t1, t2, _] = small_catalog(&mut conn).await?;
    let (ann, bob) = (user(&pool, "ann").await?, user(&pool, "bob").await?);
    let at = time("2024-05-01T10:00:00.123Z")?;

    // Twice in one call, then again.
    let same = [play(ann, &t1, at), play(ann, &t1, at)];
    assert_eq!(plays::insert(&mut conn, &same).await?, 1);
    assert_eq!(plays::insert(&mut conn, &same).await?, 0);
    // Another user, track or time is another play.
    let others = [
        play(bob, &t1, at),
        play(ann, &t2, at),
        play(ann, &t1, at + Duration::milliseconds(1)),
    ];
    assert_eq!(plays::insert(&mut conn, &others).await?, 3);
    assert_eq!(plays::insert(&mut conn, &[]).await?, 0);

    // The constraint itself, without ON CONFLICT.
    let direct =
        sqlx::query("INSERT INTO plays (user_id, track_id, played_at) VALUES ($1, 't1', $2)")
            .bind(ann)
            .bind(at)
            .execute(&pool)
            .await;
    let error = direct.err().ok_or("a duplicate was stored")?;
    let constraint = error
        .as_database_error()
        .and_then(|error| error.constraint());
    assert_eq!(constraint, Some("plays_user_track_time_key"));
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn first_listen_only_moves_back(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let [t1, ..] = small_catalog(&mut conn).await?;
    let ann = user(&pool, "ann").await?;
    let first_after = async |conn: &mut sqlx::PgConnection, at: &str| -> TestResult<_> {
        plays::insert(conn, &[play(ann, &t1, time(at)?)]).await?;
        Ok(users::get(&pool, ann)
            .await?
            .and_then(|user| user.first_listened_at))
    };
    let may = time("2024-05-01T00:00:00Z")?;
    let april = time("2024-04-01T00:00:00Z")?;
    assert_eq!(
        first_after(&mut conn, "2024-05-01T00:00:00Z").await?,
        Some(may)
    );
    assert_eq!(
        first_after(&mut conn, "2024-06-01T00:00:00Z").await?,
        Some(may)
    );
    assert_eq!(
        first_after(&mut conn, "2024-04-01T00:00:00Z").await?,
        Some(april)
    );
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn blacklist_covers_old_and_new_plays(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let [t1, _, t3] = small_catalog(&mut conn).await?;
    let ann = user(&pool, "ann").await?;
    let at = time("2024-05-01T10:00:00Z")?;
    let visible = async || -> TestResult<Vec<String>> {
        let history = plays::history(&pool, ann, None, 0, 10).await?;
        Ok(history
            .into_iter()
            .map(|entry| entry.play.track_id)
            .collect())
    };

    plays::insert(
        &mut conn,
        &[play(ann, &t1, at), play(ann, &t3, at + Duration::hours(1))],
    )
    .await?;
    users::blacklist_artist(&mut conn, ann, "a1").await?;
    users::blacklist_artist(&mut conn, ann, "a1").await?;
    // `t3` only features `a1`, so it stays.
    assert_eq!(visible().await?, ["t3"]);
    plays::insert(&mut conn, &[play(ann, &t1, at + Duration::hours(2))]).await?;
    assert_eq!(visible().await?, ["t3"]);
    let settings = users::get(&pool, ann).await?.ok_or("no user")?.settings;
    assert_eq!(settings.blacklisted_artists, ["a1"]);
    // Ranks count hidden plays.
    let rank = stats::rank(&pool, ann, ItemKind::Artist, "a1")
        .await?
        .ok_or("no rank")?;
    assert!(rank.is_first);

    users::unblacklist_artist(&mut conn, ann, "a1").await?;
    assert_eq!(visible().await?, ["t1", "t3", "t1"]);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn a_failed_poll_stores_nothing(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let ann = user(&pool, "ann").await?;
    let before = users::last_polled_at(&pool, ann).await?;
    let at = time("2024-05-01T10:00:00Z")?;
    let t1 = track("t1", "b1", &["a1"]);
    let mut poll = Poll {
        artists: vec![artist("a1")],
        albums: vec![album("b1", "a1")],
        plays: vec![play(ann, &t1, at), play(uuid::Uuid::nil(), &t1, at)],
        tracks: vec![t1],
    };
    // The second play belongs to nobody, which fails after the catalog writes.
    assert!(plays::record_poll(&mut conn, ann, at, &poll).await.is_err());
    assert!(catalog::tracks(&pool, &["t1".to_owned()]).await?.is_empty());
    assert_eq!(users::last_polled_at(&pool, ann).await?, before);

    // The connection is usable again, and a correct poll goes through.
    poll.plays.pop();
    assert_eq!(plays::record_poll(&mut conn, ann, at, &poll).await?, 1);
    assert_eq!(users::last_polled_at(&pool, ann).await?, Some(at));
    assert_eq!(plays::history(&pool, ann, None, 0, 10).await?.len(), 1);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn finds_plays_close_in_time(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let [t1, t2, _] = small_catalog(&mut conn).await?;
    let ann = user(&pool, "ann").await?;
    let at = time("2024-05-01T10:00:00Z")?;
    let after = |seconds| at + Duration::seconds(seconds);
    plays::insert(&mut conn, &[play(ann, &t1, at)]).await?;
    let half_minute = Duration::seconds(30);
    assert!(plays::exists_close_to(&pool, ann, "t1", after(29), half_minute).await?);
    assert!(plays::exists_close_to(&pool, ann, "t1", after(-29), half_minute).await?);
    assert!(!plays::exists_close_to(&pool, ann, "t1", after(30), half_minute).await?);
    assert!(!plays::exists_close_to(&pool, ann, "t2", at, half_minute).await?);

    // Each play is compared with the one before it, also when that is deleted.
    let more = [
        play(ann, &t1, after(20)),
        play(ann, &t1, after(45)),
        play(ann, &t2, after(1)),
        play(ann, &t1, after(80)),
    ];
    plays::insert(&mut conn, &more).await?;
    assert_eq!(repair::delete_close_duplicates(&pool, ann, 30).await?, 2);
    let left = plays::history(&pool, ann, None, 0, 10).await?;
    let left: Vec<_> = left.iter().map(|entry| entry.play.played_at).collect();
    assert_eq!(left, [after(80), after(1), at]);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn catalog_round_trip(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let tracks = small_catalog(&mut conn).await?;
    let ids: Vec<_> = tracks.iter().map(|track| track.id.clone()).collect();
    let stored = catalog::tracks(&pool, &ids).await?;
    for track in &tracks {
        assert_eq!(stored.get(&track.id), Some(track));
    }
    let id = "b1".to_owned();
    assert_eq!(
        catalog::albums(&pool, std::slice::from_ref(&id))
            .await?
            .get(&id),
        Some(&album("b1", "a1"))
    );
    let id = "a1".to_owned();
    assert_eq!(
        catalog::artists(&pool, std::slice::from_ref(&id))
            .await?
            .get(&id),
        Some(&artist("a1"))
    );

    // Known rows are kept as they are, artists included.
    let changed = track("t1", "b2", &["a2", "a1"]);
    assert_eq!(catalog::insert_tracks(&mut conn, &[changed]).await?, 0);
    assert_eq!(
        catalog::tracks(&pool, &ids).await?.get("t1"),
        tracks.first()
    );

    let wanted = ["t1".to_owned(), "t9".to_owned(), "t9".to_owned()];
    assert_eq!(catalog::unknown_tracks(&pool, &wanted).await?, ["t9"]);
    assert_eq!(
        catalog::unknown_albums(&pool, &["b1".to_owned()])
            .await?
            .len(),
        0
    );
    assert_eq!(
        catalog::unknown_artists(&pool, &["a9".to_owned()]).await?,
        ["a9"]
    );

    let details = catalog::track_details(&pool, &ids).await?;
    let artists: Vec<_> = details
        .get("t3")
        .into_iter()
        .flat_map(|t| &t.artists)
        .map(|a| a.id.as_str())
        .collect();
    assert_eq!(artists, ["a2", "a1"]);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn search_takes_text_literally(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let mut remix = track("t1", "b1", &["a1"]);
    remix.name = "100% (Live) [Rémix]".to_owned();
    catalog::insert_tracks(&mut conn, &[remix, track("t2", "b1", &["a1"])]).await?;
    for (text, matches) in [
        ("(((", 0),
        ("(live", 1),
        ("100%", 1),
        ("[RÉM", 1),
        ("track", 1),
        (".*", 0),
        ("_", 0),
        ("\\", 0),
    ] {
        assert_eq!(
            catalog::search_tracks(&pool, text).await?.len(),
            matches,
            "{text}"
        );
    }
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn affinity_with_a_user_without_plays(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let [t1, t2, _] = small_catalog(&mut conn).await?;
    let (ann, bob) = (user(&pool, "ann").await?, user(&pool, "bob").await?);
    let at = time("2024-05-01T10:00:00Z")?;
    let hours = |hours| at + Duration::hours(hours);
    let plays = [
        play(ann, &t1, at),
        play(ann, &t1, hours(1)),
        play(ann, &t1, hours(2)),
        play(ann, &t2, hours(3)),
    ];
    plays::insert(&mut conn, &plays).await?;

    let (year, mode) = (year_2024()?, AffinityMode::Average);
    let ranking = affinity::tracks(&pool, &[ann, bob], year, mode, 10).await?;
    let [first, second] = ranking.as_slice() else {
        return Err("expected two tracks".into());
    };
    assert_eq!(
        (first.item.track.id.as_str(), first.average, first.minima),
        ("t1", 0.375, 0.0)
    );
    assert_eq!(
        (second.item.track.id.as_str(), second.average),
        ("t2", 0.125)
    );
    let shares = first
        .users
        .iter()
        .map(|user| (user.user_id, user.count, user.share));
    let mut expected = [(ann, 3, 0.75), (bob, 0, 0.0)];
    expected.sort_by_key(|share| share.0);
    assert_eq!(shares.collect::<Vec<_>>(), expected);

    // The same user twice counts once.
    let ranking = affinity::artists(&pool, &[ann, ann], year, mode, 10).await?;
    assert_eq!(
        ranking
            .first()
            .map(|entry| (entry.average, entry.users.len())),
        Some((1.0, 1))
    );
    assert!(
        affinity::albums(&pool, &[bob], year, mode, 10)
            .await?
            .is_empty()
    );
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn statistics_of_nothing(pool: PgPool) -> TestResult {
    let ann = user(&pool, "ann").await?;
    let user = users::get(&pool, ann).await?.ok_or("no user")?;
    let who = Listener::new(&user, "Europe/Paris");
    let year = year_2024()?;
    assert!(
        stats::songs_per(&pool, who, year, TimeSplit::All)
            .await?
            .is_empty()
    );
    assert!(
        stats::time_per(&pool, who, year, TimeSplit::Day)
            .await?
            .is_empty()
    );
    assert!(
        stats::top(&pool, who, year, ItemKind::Album, 0, 10)
            .await?
            .is_empty()
    );
    assert!(stats::longest_sessions(&pool, ann, year).await?.is_empty());
    assert_eq!(stats::rank(&pool, ann, ItemKind::Track, "t1").await?, None);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn tokens_and_settings(pool: PgPool) -> TestResult {
    let ann = user(&pool, "ann").await?;
    let expires_at = time("2030-01-01T00:00:00Z")?;
    users::set_tokens(&pool, ann, "access", Some("refresh"), expires_at).await?;
    users::set_tokens(&pool, ann, "access 2", None, expires_at).await?;
    let tokens = users::tokens(&pool, ann).await?.ok_or("no tokens")?;
    assert_eq!(tokens.access_token.as_deref(), Some("access 2"));
    assert_eq!(tokens.refresh_token.as_deref(), Some("refresh"));
    users::set_tokens(&pool, ann, "access 3", Some("rotated"), expires_at).await?;
    let tokens = users::tokens(&pool, ann).await?.ok_or("no tokens")?;
    assert_eq!(tokens.refresh_token.as_deref(), Some("rotated"));
    let printed = format!("{tokens:?}");
    assert!(!printed.contains("access 3") && !printed.contains("rotated"));

    let settings =
        async || -> TestResult<_> { Ok(users::get(&pool, ann).await?.ok_or("no user")?.settings) };
    let before = settings().await?;
    let update = SettingsUpdate {
        dark_mode: Some(DarkMode::Dark),
        timezone: Some(Some("Asia/Tokyo".to_owned())),
        ..Default::default()
    };
    users::update_settings(&pool, ann, &update).await?;
    let after = settings().await?;
    assert_eq!(after.timezone.as_deref(), Some("Asia/Tokyo"));
    assert_eq!(
        (after.dark_mode, after.nb_elements),
        (DarkMode::Dark, before.nb_elements)
    );
    users::update_settings(&pool, ann, &SettingsUpdate::default()).await?;
    assert_eq!(settings().await?, after);
    let reset = SettingsUpdate {
        timezone: Some(None),
        ..Default::default()
    };
    users::update_settings(&pool, ann, &reset).await?;
    assert_eq!(settings().await?.timezone, None);
    assert!(users::timezone_exists(&pool, "Asia/Tokyo").await?);
    assert!(!users::timezone_exists(&pool, "Not/AZone").await?);

    users::rename(&pool, ann, "Ann").await?;
    users::set_public_token(&pool, ann, Some("public")).await?;
    assert_eq!(users::id_by_public_token(&pool, "public").await?, Some(ann));
    users::set_public_token(&pool, ann, None).await?;
    assert_eq!(users::id_by_public_token(&pool, "public").await?, None);
    assert_eq!(
        users::get(&pool, ann).await?.map(|user| user.username),
        Some("Ann".to_owned())
    );
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn an_admin_always_remains(pool: PgPool) -> TestResult {
    let (ann, bob) = (user(&pool, "ann").await?, user(&pool, "bob").await?);
    let accounts = users::accounts(&pool).await?;
    assert_eq!(
        accounts.iter().map(|a| (a.id, a.admin)).collect::<Vec<_>>(),
        [(ann, true), (bob, false)]
    );

    let mut conn = pool.acquire().await?;
    assert!(!users::set_admin(&mut conn, ann, false).await?);
    assert!(users::set_admin(&mut conn, bob, true).await?);

    // Both step down at the same time: one of them has to stay.
    let mut other = pool.acquire().await?;
    let (first, second) = tokio::join!(
        users::set_admin(&mut conn, ann, false),
        users::set_admin(&mut other, bob, false),
    );
    assert_ne!(first?, second?);
    let admins = users::accounts(&pool)
        .await?
        .iter()
        .filter(|account| account.admin)
        .count();
    assert_eq!(admins, 1);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn deleting_a_user_keeps_what_others_play(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let [t1, _, t3] = small_catalog(&mut conn).await?;
    let (ann, bob) = (user(&pool, "ann").await?, user(&pool, "bob").await?);
    let at = time("2024-05-01T10:00:00Z")?;
    plays::insert(
        &mut conn,
        &[play(ann, &t1, at), play(ann, &t3, at), play(bob, &t1, at)],
    )
    .await?;

    assert!(users::delete(&mut conn, ann).await?);
    assert!(!users::delete(&mut conn, ann).await?);
    let all = ["t1", "t2", "t3"].map(str::to_owned);
    assert_eq!(
        catalog::tracks(&pool, &all)
            .await?
            .keys()
            .collect::<Vec<_>>(),
        ["t1"]
    );
    assert_eq!(
        catalog::unknown_albums(&pool, &["b1", "b2"].map(str::to_owned)).await?,
        ["b2"]
    );
    assert_eq!(
        catalog::unknown_artists(&pool, &["a1", "a2"].map(str::to_owned)).await?,
        ["a2"]
    );
    assert_eq!(plays::history(&pool, bob, None, 0, 10).await?.len(), 1);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn repairs_plays_of_unknown_tracks(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let ann = user(&pool, "ann").await?;
    users::blacklist_artist(&mut conn, ann, "a1").await?;
    let t1 = track("t1", "b1", &["a1", "a2"]);
    let mut unknown = play(ann, &t1, time("2024-05-01T10:00:00Z")?);
    (unknown.album_id, unknown.primary_artist_id) = (None, None);
    unknown.artist_ids.clear();
    unknown.duration_ms = 0;
    plays::insert(&mut conn, &[unknown]).await?;

    assert_eq!(repair::missing_tracks(&pool).await?, ["t1"]);
    assert_eq!(repair::complete_plays(&pool).await?, 0);
    catalog::insert_tracks(&mut conn, &[t1]).await?;
    assert!(repair::missing_tracks(&pool).await?.is_empty());
    assert_eq!(repair::missing_albums(&pool).await?, ["b1"]);
    let mut artists = repair::missing_artists(&pool).await?;
    artists.sort();
    assert_eq!(artists, ["a1", "a2"]);

    assert_eq!(repair::complete_plays(&pool).await?, 1);
    assert_eq!(repair::complete_plays(&pool).await?, 0);
    // Now that the artist is known, the blacklist applies.
    assert!(plays::history(&pool, ann, None, 0, 10).await?.is_empty());
    users::unblacklist_artist(&mut conn, ann, "a1").await?;
    let history = plays::history(&pool, ann, None, 0, 10).await?;
    let play = history.first().map(|entry| &entry.play).ok_or("no play")?;
    assert_eq!(
        (play.album_id.as_deref(), play.duration_ms),
        (Some("b1"), 200_000)
    );
    assert_eq!(play.artist_ids, ["a1", "a2"]);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn import_jobs_run_one_at_a_time(pool: PgPool) -> TestResult {
    use ImportStatus::{Failure, FailureRemoved, Progress};
    let (ann, bob) = (user(&pool, "ann").await?, user(&pool, "bob").await?);
    let files = ["data/imports/1".to_owned()];
    let job = import_jobs::create(&pool, ann, ImportKind::Privacy, 10, &files).await?;
    let job = job.ok_or("not created")?;
    assert_eq!(
        import_jobs::create(&pool, ann, ImportKind::MongoDb, 1, &[]).await?,
        None
    );
    assert!(
        import_jobs::create(&pool, bob, ImportKind::MongoDb, 1, &[])
            .await?
            .is_some()
    );

    import_jobs::set_progress(&pool, job, 4, 12).await?;
    assert_eq!(import_jobs::fail_interrupted(&pool).await?, 2);
    let jobs = import_jobs::list(&pool, ann).await?;
    let [stored] = jobs.as_slice() else {
        return Err("expected one job".into());
    };
    assert_eq!((stored.kind, stored.status), (ImportKind::Privacy, Failure));
    assert_eq!((stored.current, stored.total), (4, 12));

    assert_eq!(
        import_jobs::file_paths(&pool, ann, job).await?,
        Some(files.to_vec())
    );
    assert_eq!(import_jobs::file_paths(&pool, bob, job).await?, None);
    assert!(import_jobs::change_status(&pool, job, Failure, FailureRemoved).await?);
    assert!(!import_jobs::change_status(&pool, job, Failure, Progress).await?);
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn instance_data_has_one_row(pool: PgPool) -> TestResult {
    let preferences = instance::preferences(&pool).await?;
    assert!(preferences.allow_registrations && preferences.allow_affinity);
    let update = GlobalPreferencesUpdate {
        allow_affinity: Some(false),
        ..Default::default()
    };
    let preferences = instance::update_preferences(&pool, update).await?;
    assert!(preferences.allow_registrations && !preferences.allow_affinity);
    assert_eq!(instance::preferences(&pool).await?, preferences);

    assert_eq!(instance::jwt_key(&pool, "first").await?, "first");
    assert_eq!(instance::jwt_key(&pool, "second").await?, "first");
    Ok(())
}

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn merging_accounts_keeps_every_play_once(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let [t1, t2, _] = small_catalog(&mut conn).await?;
    let (ann, old) = (user(&pool, "ann").await?, user(&pool, "old").await?);
    let bob = user(&pool, "bob").await?;
    let at = time("2024-05-01T10:00:00Z")?;
    let earlier = at - Duration::days(900);
    let all = [
        play(ann, &t1, at),
        play(old, &t1, at),
        play(old, &t2, at),
        play(old, &t1, earlier),
        play(bob, &t1, at),
    ];
    plays::insert(&mut conn, &all).await?;
    users::set_public_token(&pool, old, Some("shared-link")).await?;
    users::blacklist_artist(&mut conn, old, "a1").await?;

    // An import may still be adding plays.
    let job = import_jobs::create(&pool, bob, ImportKind::MongoDb, 1, &[]).await?;
    let merge = users::merge(&mut conn, old, ann).await?;
    assert_eq!(merge, Merge::ImportRunning);
    let job = job.ok_or("no job")?;
    import_jobs::change_status(&pool, job, ImportStatus::Progress, ImportStatus::Success).await?;

    let merge = users::merge(&mut conn, old, ann).await?;
    assert_eq!(merge, Merge::Done { moved: 2 });
    assert_eq!(users::get(&pool, old).await?, None);
    let user = users::get(&pool, ann).await?.ok_or("ann is gone")?;
    assert_eq!(user.first_listened_at, Some(earlier));
    assert_eq!(user.public_token.as_deref(), Some("shared-link"));
    assert_eq!(user.settings.blacklisted_artists, ["a1"]);
    let count = |sql: &'static str| sqlx::query_scalar::<_, i64>(sql).bind(ann).fetch_one(&pool);
    let plays = "SELECT count(*) FROM plays WHERE user_id = $1";
    assert_eq!(count(plays).await?, 3);
    // Hidden like the plays that were moved, bob's is not.
    let shown = "SELECT count(*) FROM plays
                 WHERE NOT blacklisted_by_artist AND (user_id = $1 OR user_id <> $1)";
    assert_eq!(count(shown).await?, 1);

    let again = users::merge(&mut conn, old, ann).await?;
    assert_eq!(again, Merge::NotFound);
    Ok(())
}
