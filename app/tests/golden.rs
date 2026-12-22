//! Imports an invented listening history from MongoDB and checks that every
//! statistic matches what the original TypeScript queries returned for it.
//! See `golden/README.md`.
#![cfg(feature = "ssr")]

mod common;

use app::server::{
    db::{
        affinity, catalog, listening, plays,
        stats::{self, Listener},
        users,
    },
    mongo_import,
};
use chrono::DateTime;
use common::TestResult;
use serde_json::{Map, Value, json};
use shared::{
    play::{FirstAndLast, HistoryEntry},
    stats::{
        Affinity, AffinityMode, Counted, Interval, ItemKind, PerPeriod, Rank, Ranking, TimeSplit,
    },
    user::User,
};
use sqlx::PgPool;

const KINDS: [ItemKind; 3] = [ItemKind::Track, ItemKind::Album, ItemKind::Artist];

#[sqlx::test(migrator = "app::server::db::MIGRATOR")]
async fn matches_the_original_queries(pool: PgPool) -> TestResult {
    let source = common::mongo().await?;
    common::load_dataset(&source).await?;
    let report = mongo_import::run(&source, &pool, |_| ()).await?;
    source.drop().await?;
    assert_eq!(
        (report.new_users, report.new_plays, report.skipped),
        (2, 2101, 0)
    );

    let expected: Value = serde_json::from_str(include_str!("golden/expected.json"))?;
    let dataset: Value = serde_json::from_str(include_str!("golden/dataset.json"))?;
    let mut listeners = Vec::new();
    for number in 1..=2 {
        let id = users::id_by_spotify_id(&pool, &format!("spotify-user-{number}")).await?;
        listeners.push(
            users::get(&pool, id.ok_or("no user")?)
                .await?
                .ok_or("no user")?,
        );
    }

    let mut intervals = Vec::new();
    for wanted in expected["intervals"].as_array().ok_or("no intervals")? {
        let time = |name: &str| {
            wanted[name]
                .as_i64()
                .and_then(DateTime::from_timestamp_millis)
        };
        let interval = Interval {
            start: time("start").ok_or("no start")?,
            end: time("end").ok_or("no end")?,
        };
        let mut statistics_of_users = Vec::new();
        for user in &listeners {
            statistics_of_users.push(statistics(&pool, user, interval).await?);
        }
        intervals.push(json!({
            "start": wanted["start"],
            "end": wanted["end"],
            "users": statistics_of_users,
            "affinity": affinities(&pool, &listeners, interval).await?,
        }));
    }
    let mut details_of_users = Vec::new();
    for user in &listeners {
        details_of_users.push(details(&pool, user, &dataset).await?);
    }
    let search = json!({
        "artist": sorted(catalog::search_artists(&pool, "ARTIST").await?.into_iter().map(|a| a.id)),
        "track": sorted(catalog::search_tracks(&pool, "track 1").await?.into_iter().map(|t| t.track.id)),
        "album": sorted(catalog::search_albums(&pool, "album 2").await?.into_iter().map(|a| a.album.id)),
    });

    let actual = json!({ "intervals": intervals, "details": details_of_users, "search": search });
    let mut differences = Vec::new();
    compare("", &expected, &actual, &mut differences);
    assert!(
        differences.is_empty(),
        "{} differences, first ones:\n{}",
        differences.len(),
        differences
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    Ok(())
}

async fn statistics(pool: &PgPool, user: &User, interval: Interval) -> TestResult<Value> {
    let who = Listener::new(user, "Europe/Paris");
    let mut splits = Map::new();
    for split in [
        TimeSplit::All,
        TimeSplit::Hour,
        TimeSplit::Day,
        TimeSplit::Week,
        TimeSplit::Month,
        TimeSplit::Year,
    ] {
        if split == TimeSplit::Hour && (interval.end - interval.start).num_days() > 40 {
            continue;
        }
        let artists = rankings(
            stats::most_listened_artists(pool, who, interval, split).await?,
            |a| &a.id,
        );
        let value = json!({
            "most_listened_songs":
                rankings(stats::most_listened_songs(pool, who, interval, split).await?, |t| &t.track.id),
            "most_listened_artists": artists,
            // The original has two queries for the same ranking.
            "best_artists": artists,
            "different_artists":
                rankings(stats::different_artists(pool, who, interval, split).await?, |a| &a.id),
            "songs": periods(stats::songs_per(pool, who, interval, split).await?,
                |songs| json!([songs.count, songs.differents])),
            "time": periods(stats::time_per(pool, who, interval, split).await?,
                |time| json!(time.duration_ms)),
            "release_year": periods(stats::average_release_year(pool, who, interval, split).await?,
                |average| json!([round(average.year), average.count])),
            "featurings": periods(stats::featurings(pool, who, interval, split).await?,
                |f| json!([f.by_artist_count, f.total_artists, f.count, round(f.average)])),
        });
        splits.insert(split.to_string(), value);
    }

    let mut tops = Map::new();
    let mut hours = Map::new();
    for kind in KINDS {
        let top = stats::top(pool, who, interval, kind, 3, 8).await?;
        tops.insert(
            kind.to_string(),
            top.iter()
                .map(|t| {
                    json!([
                        t.id,
                        t.count,
                        t.duration_ms,
                        t.differents,
                        t.total_count,
                        t.total_duration_ms
                    ])
                })
                .collect(),
        );
        let best = stats::best_of_hour(pool, who, interval, kind).await?;
        hours.insert(
            kind.to_string(),
            best.iter()
                .map(|hour| {
                    let items = hour
                        .items
                        .iter()
                        .map(|i| (item_id(&i.item), i.count))
                        .collect();
                    json!([hour.hour, hour.total, open_ties(items)])
                })
                .collect(),
        );
    }

    let history = plays::history(pool, user.id, Some(interval), 5, 20).await?;
    let sessions = stats::longest_sessions(pool, user.id, interval).await?;
    Ok(json!({
        "splits": splits,
        "tops": tops,
        "hours": hours,
        "by_hour": stats::by_hour(pool, who, interval).await?
            .iter().map(|h| json!([h.hour, h.count])).collect::<Vec<_>>(),
        "history": history.iter().map(|entry| json!([
            entry.play.track_id,
            entry.play.played_at.timestamp_millis(),
            entry.details.album.as_ref().map(|album| &album.id),
            sorted(entry.details.artists.iter().map(|a| a.id.clone())),
        ])).collect::<Vec<_>>(),
        "sessions": sessions.iter().map(|session| json!([
            session.length_ms,
            session.plays.iter()
                .map(|p| json!([p.play.track_id, p.play.played_at.timestamp_millis()]))
                .collect::<Vec<_>>(),
        ])).collect::<Vec<_>>(),
    }))
}

async fn details(pool: &PgPool, user: &User, dataset: &Value) -> TestResult<Value> {
    let timezone = Listener::new(user, "Europe/Paris").timezone;
    let ids = |name: &str| -> Vec<String> {
        let items = dataset[name].as_array().into_iter().flatten();
        items
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect()
    };
    let (mut artists, mut albums, mut tracks) = (Map::new(), Map::new(), Map::new());

    for id in ids("artists") {
        let kind = ItemKind::Artist;
        let total = listening::totals(pool, user.id, kind, &id).await?;
        let months = listening::best_months(pool, user.id, timezone, kind, &id).await?;
        let songs = listening::top_tracks_of_artist(pool, user.id, &id, 10).await?;
        let top_albums = listening::top_albums_of_artist(pool, user.id, &id, 10).await?;
        let hours = listening::artist_by_hour(pool, user.id, timezone, &id).await?;
        let value = json!({
            "total": [total.count, total.differents],
            "ends": ends(listening::first_and_last(pool, user.id, kind, &id).await?),
            "months": best_months(months),
            "songs": open_ties(counted(songs, |t| &t.track.id)),
            "albums": open_ties(counted(top_albums, |a| &a.id)),
            "hours": hours.iter().map(|h| json!([h.hour, h.count, h.duration_ms])).collect::<Vec<_>>(),
            "rank": rank(stats::rank(pool, user.id, kind, &id).await?),
        });
        artists.insert(id, value);
    }
    for id in ids("albums") {
        let kind = ItemKind::Album;
        let songs = listening::tracks_of_album(pool, user.id, &id).await?;
        let value = json!({
            "ends": ends(listening::first_and_last(pool, user.id, kind, &id).await?),
            "songs": open_ties(counted(songs, |t| &t.id)),
            "rank": rank(stats::rank(pool, user.id, kind, &id).await?),
        });
        albums.insert(id, value);
    }
    for id in ids("tracks") {
        let kind = ItemKind::Track;
        let months = listening::best_months(pool, user.id, timezone, kind, &id).await?;
        let recent = listening::recent_plays(pool, user.id, &id, 10).await?;
        let value = json!({
            "total": listening::totals(pool, user.id, kind, &id).await?.count,
            "ends": ends(listening::first_and_last(pool, user.id, kind, &id).await?),
            "months": best_months(months),
            "recent": recent.iter().map(|p| p.played_at.timestamp_millis()).collect::<Vec<_>>(),
            "rank": rank(stats::rank(pool, user.id, kind, &id).await?),
        });
        tracks.insert(id, value);
    }
    Ok(json!({ "artist": artists, "album": albums, "track": tracks }))
}

async fn affinities(pool: &PgPool, listeners: &[User], interval: Interval) -> TestResult<Value> {
    let ids: Vec<_> = listeners.iter().map(|user| user.id).collect();
    let mut modes = Map::new();
    for mode in [AffinityMode::Average, AffinityMode::Minima] {
        let tracks = affinity::tracks(pool, &ids, interval, mode, 30).await?;
        let albums = affinity::albums(pool, &ids, interval, mode, 50).await?;
        let artists = affinity::artists(pool, &ids, interval, mode, 50).await?;
        let value = json!({
            "track": shares(mode, tracks, |item| &item.track.id),
            "album": shares(mode, albums, |item| &item.album.id),
            "artist": shares(mode, artists, |item| &item.id),
        });
        modes.insert(mode.to_string(), value);
    }
    Ok(Value::Object(modes))
}

// The helpers below bring results into the shape that `generate.ts` writes.

fn round(number: f64) -> f64 {
    (number * 1e9).round() / 1e9
}

fn sorted(ids: impl Iterator<Item = String>) -> Vec<String> {
    let mut ids: Vec<_> = ids.collect();
    ids.sort();
    ids
}

fn item_id(item: &shared::stats::Item) -> String {
    use shared::stats::Item;
    match item {
        Item::Track(track) => track.id.clone(),
        Item::Album(album) => album.id.clone(),
        Item::Artist(artist) => artist.id.clone(),
    }
}

fn periods<T>(rows: Vec<PerPeriod<T>>, value: impl Fn(T) -> Value) -> Value {
    rows.into_iter()
        .map(|row| json!([row.period, value(row.value)]))
        .collect()
}

fn rankings<T>(rows: Vec<PerPeriod<Ranking<T>>>, id: impl Fn(&T) -> &String) -> Value {
    periods(rows, |ranking| {
        ranking
            .items
            .iter()
            .map(|i| json!([id(&i.item), i.count]))
            .collect()
    })
}

fn counted<T>(rows: Vec<Counted<T>>, id: impl Fn(&T) -> &String) -> Vec<(String, i64)> {
    rows.iter()
        .map(|row| (id(&row.item).clone(), row.count))
        .collect()
}

fn open_ties<N: PartialOrd + Copy + serde::Serialize>(pairs: Vec<(String, N)>) -> Value {
    let counts: Vec<_> = pairs.iter().map(|pair| pair.1).collect();
    let mut items: Vec<_> = pairs
        .into_iter()
        .filter(|pair| Some(&pair.1) != counts.last())
        .collect();
    items.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    json!({ "counts": counts, "items": items })
}

fn best_months(rows: Vec<shared::stats::BestPeriod>) -> Value {
    let name = |p: shared::stats::Period| format!("{}-{}", p.year, p.month.unwrap_or_default());
    open_ties(
        rows.into_iter()
            .map(|row| (name(row.period), row.count))
            .collect(),
    )
}

fn ends(ends: Option<FirstAndLast<HistoryEntry>>) -> Value {
    json!(ends.map(|ends| [ends.first, ends.last].map(|end| end.play.played_at.timestamp_millis())))
}

fn rank(rank: Option<Rank>) -> Value {
    json!(rank.map(|rank| json!([
        rank.index.unwrap_or(-1),
        rank.is_first,
        rank.is_last,
        rank.around.iter().map(|item| json!([item.id, item.count])).collect::<Vec<_>>(),
    ])))
}

fn shares<T>(mode: AffinityMode, rows: Vec<Affinity<T>>, id: impl Fn(&T) -> &String) -> Value {
    let score = |row: &Affinity<T>| match mode {
        AffinityMode::Average => row.average,
        AffinityMode::Minima => row.minima,
    };
    open_ties(
        rows.iter()
            .map(|row| (id(&row.item).clone(), round(score(row))))
            .collect(),
    )
}

fn compare(path: &str, expected: &Value, actual: &Value, differences: &mut Vec<String>) {
    match (expected, actual) {
        (Value::Object(left), Value::Object(right)) if left.len() == right.len() => {
            for (key, value) in left {
                compare(
                    &format!("{path}.{key}"),
                    value,
                    right.get(key).unwrap_or(&Value::Null),
                    differences,
                );
            }
        }
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => {
            for (index, (left, right)) in left.iter().zip(right).enumerate() {
                compare(&format!("{path}[{index}]"), left, right, differences);
            }
        }
        (Value::Number(left), Value::Number(right)) if left.as_f64() == right.as_f64() => {}
        _ if expected == actual => {}
        _ => {
            let short = |value: &Value| value.to_string().chars().take(300).collect::<String>();
            differences.push(format!(
                "{path}\n  expected {}\n  actual   {}",
                short(expected),
                short(actual)
            ));
        }
    }
}
