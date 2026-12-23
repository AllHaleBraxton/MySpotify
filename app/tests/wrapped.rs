//! Wrapped against a real PostgreSQL server.
#![cfg(feature = "ssr")]

mod common;

use app::{
    api::{
        ApiError,
        account::GeneratePublicToken,
        wrapped::{LoadWrapped, LoadYearTops},
    },
    server::{
        db::{
            plays,
            stats::Listener,
            users,
            wrapped::{interval, today},
        },
        wrapped,
    },
};
use common::{TestResult, play, server::Server, small_catalog, time, user};
use reqwest::StatusCode;
use shared::{
    stats::{HourCount, SongCount},
    wrapped::year_shown_on,
};
use sqlx::PgPool;

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn counts_january_to_november_where_the_user_lives(pool: PgPool) -> TestResult {
    let mut conn = pool.acquire().await?;
    let [t1, t2, t3] = small_catalog(&mut conn).await?;
    let ann = user(&pool, "ann").await?;
    // New York is 5 hours behind in winter.
    let listened = [
        // December 31 of the year before, so `a1` is not new
        (&t1, "2025-01-01T04:59:59.999Z"),
        // The first and the last moment that count
        (&t1, "2025-01-01T05:00:00Z"),
        (&t1, "2025-12-01T04:59:59.999Z"),
        // December 1
        (&t2, "2025-12-01T05:00:00Z"),
        // Three days in a row, with a session of two songs on the first
        (&t3, "2025-03-10T15:00:00Z"),
        (&t3, "2025-03-10T15:04:00Z"),
        (&t3, "2025-03-11T15:00:00Z"),
        (&t3, "2025-03-12T15:00:00Z"),
    ];
    let mut new = Vec::new();
    for (track, at) in listened {
        new.push(play(ann, track, time(at)?));
    }
    plays::insert(&mut conn, &new).await?;

    let ann_user = users::get(&pool, ann).await?.ok_or("no user")?;
    let listener = Listener::new(&ann_user, "America/New_York");
    let year = wrapped::load(&pool, listener, 2025).await?;
    assert_eq!(year.year, 2025);
    assert_eq!(
        year.songs,
        SongCount {
            count: 6,
            differents: 2
        }
    );
    assert_eq!(year.duration_ms, 6 * 200_000);
    assert_eq!((year.artists, year.new_artists), (2, 1));
    let ids = |items: &[shared::stats::TopItem]| -> Vec<_> {
        items
            .iter()
            .map(|item| (item.id.clone(), item.count))
            .collect()
    };
    let expected = |first: &str, second: &str| vec![(first.to_owned(), 4), (second.to_owned(), 2)];
    assert_eq!(ids(&year.top_tracks), expected("t3", "t1"));
    assert_eq!(ids(&year.top_artists), expected("a2", "a1"));
    assert_eq!(ids(&year.top_albums), expected("b2", "b1"));
    assert_eq!(year.top_genres, ["pop", "rock"]);
    let mut months = [0; 11];
    (months[0], months[2], months[10]) = (200_000, 800_000, 200_000);
    assert_eq!(year.month_ms, months);
    let busiest = year.busiest_day.ok_or("no busiest day")?;
    assert_eq!(
        (busiest.day.to_string().as_str(), busiest.duration_ms),
        ("2025-03-10", 400_000)
    );
    // 15:00 UTC in summer time, which had started on March 9
    assert_eq!(year.favorite_hour, Some(HourCount { hour: 11, count: 4 }));
    assert_eq!(year.longest_streak, 3);
    let songs: Vec<_> = year
        .month_songs
        .iter()
        .map(|month| (month.month, month.song.track.id.as_str(), month.plays))
        .collect();
    assert_eq!(songs, [(1, "t1", 1), (3, "t3", 4), (11, "t1", 1)]);
    assert_eq!(year.month_songs[1].artist.as_deref(), Some("Artist a2"));
    // Only November 30 is in the last two months, and December 1 is not.
    let one = |id: &str| vec![(id.to_owned(), 1)];
    assert_eq!(ids(&year.late_tops.tracks), one("t1"));
    assert_eq!(ids(&year.late_tops.artists), one("a1"));
    // The only play before 2025 was in December.
    assert_eq!(year.years, [2025]);
    let tops = wrapped::year_tops(&pool, listener, 2025).await?;
    assert_eq!(
        (tops.year, tops.tops.tracks),
        (2025, year.top_tracks.clone())
    );
    assert_eq!(tops.tops.artists, year.top_artists);
    let before = wrapped::year_tops(&pool, listener, 2024).await?;
    assert!(before.tops.tracks.is_empty());
    let session = year.longest_session.ok_or("no session")?;
    assert_eq!((session.length_ms, session.songs), (440_000, 2));

    users::blacklist_artist(&mut conn, ann, "a2").await?;
    let year = wrapped::load(&pool, listener, 2025).await?;
    assert_eq!(
        (year.songs.count, year.artists, year.new_artists),
        (2, 1, 0)
    );

    // A year without plays
    let year = wrapped::load(&pool, listener, 2020).await?;
    assert_eq!((year.songs, year.duration_ms), (SongCount::default(), 0));
    assert_eq!((year.busiest_day, year.longest_streak), (None, 0));
    assert!(year.month_songs.is_empty() && year.years.is_empty());
    Ok(())
}

/// Follows the calendar, so this checks another half in December and January.
#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn follows_the_calendar(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let shown = year_shown_on(today(&pool, "Europe/Paris").await?);

    let year = ann.ask(LoadWrapped { token: None }).await?;
    assert_eq!(year.map(|year| year.year), shown);
    let page = ann.get("/").await?.text().await?;
    assert_eq!(page.contains("href=\"/wrapped\""), shown.is_some());
    assert_eq!(ann.get("/wrapped").await?.status(), StatusCode::OK);

    let stranger = server.stranger();
    let refused = stranger.call(LoadWrapped { token: None }).await?;
    assert_eq!(
        refused,
        (StatusCode::UNAUTHORIZED, Err(ApiError::NotLogged))
    );
    let token = Some(ann.ask(GeneratePublicToken {}).await?);
    stranger
        .ask(LoadWrapped {
            token: token.clone(),
        })
        .await?;
    let tops = |year| LoadYearTops {
        token: token.clone(),
        year,
    };
    assert_eq!(
        stranger
            .call(LoadYearTops {
                token: None,
                year: 2020
            })
            .await?
            .0,
        StatusCode::UNAUTHORIZED
    );
    let past = stranger.call(tops(2020)).await?.1;
    let (future, ancient) = (tops(9999), tops(-5));
    match shown {
        Some(_) => {
            assert_eq!(past?.year, 2020);
            assert_eq!(stranger.call(future).await?.1, Err(ApiError::Malformed));
            assert_eq!(stranger.call(ancient).await?.1, Err(ApiError::Malformed));
        }
        None => assert_eq!(past, Err(ApiError::NotFound)),
    }

    // Kiritimati is a day ahead of Pago Pago.
    let west = interval(&pool, "Pacific/Pago_Pago", 2026, 1).await?;
    let east = interval(&pool, "Pacific/Kiritimati", 2026, 1).await?;
    assert_eq!((west.start - east.start).num_hours(), 25);
    Ok(())
}
