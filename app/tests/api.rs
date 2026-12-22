//! Calls the server functions that show data, as a page does, through a public
//! link. The numbers themselves are checked in `golden.rs`.
#![cfg(feature = "ssr")]

mod common;

use app::{
    api::{
        ApiError,
        account::{BlacklistArtist, GeneratePublicToken, UnblacklistArtist},
        admin::Accounts,
        affinity::{AffinityAlbums, AffinityArtists, AffinityTracks},
        catalog::{Albums, Artists, LoadAlbum, LoadArtist, LoadTrack, RankOf, Search, Tracks},
        playback::Play,
        stats::{
            ArtistsPerSong, ByHour, DifferentArtists, History, MostListenedArtists,
            MostListenedSongs, ReleaseYears, SongsPer, TimePer,
        },
        tops::{BestByHour, LongestSessions, Top},
    },
    server::db::plays,
};
use common::{TestResult, server::Server, spotify::Answer};
use serde_json::json;
use shared::stats::{AffinityMode, Interval, ItemKind, TimeSplit};
use sqlx::PgPool;

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn every_function_answers(pool: PgPool) -> TestResult {
    let server = Server::start(&pool).await?;
    let ann = server.user("ann").await?;
    let mut conn = pool.acquire().await?;
    let tracks = common::small_catalog(&mut conn).await?;
    let interval = Interval {
        start: common::time("2024-01-01T00:00:00Z")?,
        end: common::time("2024-02-01T00:00:00Z")?,
    };
    // t1 twice, t3 once
    let mut listened = Vec::new();
    for (track, at) in [
        (0, "2024-01-05T10:00:00Z"),
        (0, "2024-01-05T10:04:00Z"),
        (2, "2024-01-06T10:00:00Z"),
    ] {
        listened.push(common::play(ann.id, &tracks[track], common::time(at)?));
    }
    plays::insert(&mut conn, &listened).await?;

    let token = Some(ann.ask(GeneratePublicToken {}).await?);
    let token = || token.clone();
    let guest = server.stranger();
    let split = TimeSplit::Day;

    assert_eq!(guest.ask(Accounts { token: token() }).await?.len(), 1);
    let history = History {
        token: token(),
        interval: Some(interval),
        offset: 1,
        limit: 20,
    };
    assert_eq!(guest.ask(history).await?.len(), 2);
    let songs = guest
        .ask(SongsPer {
            token: token(),
            interval,
            split,
        })
        .await?;
    assert_eq!(
        songs.iter().map(|day| day.value.count).collect::<Vec<_>>(),
        [2, 1]
    );
    let time = guest
        .ask(TimePer {
            token: token(),
            interval,
            split,
        })
        .await?;
    assert_eq!(time[0].value.duration_ms, 400_000);
    let songs = guest
        .ask(MostListenedSongs {
            token: token(),
            interval,
            split,
        })
        .await?;
    assert_eq!(songs[0].value.items[0].item.track.id, "t1");
    let artists = guest
        .ask(MostListenedArtists {
            token: token(),
            interval,
            split,
        })
        .await?;
    assert_eq!(artists[1].value.items[0].item.id, "a2");
    let artists = guest
        .ask(DifferentArtists {
            token: token(),
            interval,
            split,
        })
        .await?;
    assert_eq!(artists.len(), 2);
    let years = guest
        .ask(ReleaseYears {
            token: token(),
            interval,
            split,
        })
        .await?;
    assert!((years[0].value.year - 2001.0).abs() < 1e-9);
    let people = guest
        .ask(ArtistsPerSong {
            token: token(),
            interval,
            split,
        })
        .await?;
    assert_eq!(people[1].value.by_artist_count, [0, 1, 0, 0, 0]);
    let hours = guest
        .ask(ByHour {
            token: token(),
            interval,
        })
        .await?;
    // 10:00 UTC in Europe/Paris
    assert_eq!(
        hours
            .iter()
            .map(|hour| (hour.hour, hour.count))
            .collect::<Vec<_>>(),
        [(11, 3)]
    );

    for (kind, first) in [
        (ItemKind::Track, "t1"),
        (ItemKind::Album, "b1"),
        (ItemKind::Artist, "a1"),
    ] {
        let top = Top {
            token: token(),
            interval,
            kind,
            offset: 0,
            limit: 30,
        };
        assert_eq!(guest.ask(top).await?[0].id, first);
        let best = guest
            .ask(BestByHour {
                token: token(),
                interval,
                kind,
            })
            .await?;
        assert_eq!(best[0].total, 3);
        let id = first.to_owned();
        let rank = guest
            .ask(RankOf {
                token: token(),
                kind,
                id,
            })
            .await?;
        assert_eq!(rank.and_then(|rank| rank.index), Some(0));
    }
    let sessions = guest
        .ask(LongestSessions {
            token: token(),
            interval,
        })
        .await?;
    assert_eq!(sessions[0].length_ms, 240_000);

    let ids = |ids: [&str; 2]| ids.map(str::to_owned).to_vec();
    let found = guest
        .ask(Tracks {
            token: token(),
            ids: ids(["t2", "none"]),
        })
        .await?;
    assert_eq!((found.len(), found[0].id.as_str()), (1, "t2"));
    assert_eq!(
        guest
            .ask(Albums {
                token: token(),
                ids: ids(["b2", "b1"])
            })
            .await?[0]
            .id,
        "b2"
    );
    assert_eq!(
        guest
            .ask(Artists {
                token: token(),
                ids: ids(["a1", "a2"])
            })
            .await?
            .len(),
        2
    );
    let page = guest
        .ask(LoadArtist {
            token: token(),
            id: "a1".to_owned(),
        })
        .await?;
    assert_eq!(
        page.listening.map(|listening| listening.total.count),
        Some(2)
    );
    let page = guest
        .ask(LoadAlbum {
            token: token(),
            id: "b1".to_owned(),
        })
        .await?;
    assert_eq!(
        (page.artists[0].id.as_str(), page.tracks[0].count),
        ("a1", 2)
    );
    let page = guest
        .ask(LoadTrack {
            token: token(),
            id: "t2".to_owned(),
        })
        .await?;
    assert_eq!(
        (page.artist.map(|artist| artist.id), page.listening),
        (Some("a1".to_owned()), None)
    );
    let missing = LoadTrack {
        token: token(),
        id: "none".to_owned(),
    };
    assert_eq!(guest.call(missing).await?.1, Err(ApiError::NotFound));
    let found = guest
        .ask(Search {
            token: token(),
            text: "track t".to_owned(),
        })
        .await?;
    assert_eq!(found.tracks.len(), 3);
    let short = Search {
        token: token(),
        text: "t".to_owned(),
    };
    assert_eq!(guest.call(short).await?.1, Err(ApiError::Malformed));
    let too_many = Top {
        token: token(),
        interval,
        kind: ItemKind::Track,
        offset: 0,
        limit: 31,
    };
    assert_eq!(guest.call(too_many).await?.1, Err(ApiError::Malformed));

    let (user_ids, mode) = (vec![ann.id], AffinityMode::Minima);
    let shared = AffinityTracks {
        user_ids: user_ids.clone(),
        interval,
        mode,
    };
    assert_eq!(ann.ask(shared).await?[0].item.track.id, "t1");
    let shared = AffinityAlbums {
        user_ids: user_ids.clone(),
        interval,
        mode,
    };
    assert_eq!(ann.ask(shared).await?.len(), 2);
    let shared = AffinityArtists {
        user_ids,
        interval,
        mode,
    };
    assert_eq!(ann.ask(shared).await?.len(), 2);

    ann.ask(Play {
        track_id: "t1".to_owned(),
    })
    .await?;
    let sent = &server.spotify.requests("PUT /v1/me/player/play")[0];
    assert_eq!(sent.body, r#"{"uris":["spotify:track:t1"]}"#);
    for (status, reason, error) in [
        (404, "NO_ACTIVE_DEVICE", ApiError::NoActiveDevice),
        (403, "PREMIUM_REQUIRED", ApiError::PremiumRequired),
    ] {
        let body = json!({ "error": { "status": status, "message": "No", "reason": reason } });
        let route = "PUT /v1/me/player/play";
        server.spotify.plan(route, Answer::new(status, body));
        let track_id = "t1".to_owned();
        assert_eq!(ann.call(Play { track_id }).await?.1, Err(error));
    }

    // Hiding an artist and showing them again
    let count = async || -> TestResult<i64> {
        let split = TimeSplit::All;
        let songs = guest
            .ask(SongsPer {
                token: token(),
                interval,
                split,
            })
            .await?;
        Ok(songs[0].value.count)
    };
    ann.ask(BlacklistArtist {
        artist_id: "a1".to_owned(),
    })
    .await?;
    assert_eq!(count().await?, 1);
    ann.ask(UnblacklistArtist {
        artist_id: "a1".to_owned(),
    })
    .await?;
    assert_eq!(count().await?, 3);
    let unknown = BlacklistArtist {
        artist_id: "none".to_owned(),
    };
    assert_eq!(ann.call(unknown).await?.1, Err(ApiError::NotFound));
    Ok(())
}
