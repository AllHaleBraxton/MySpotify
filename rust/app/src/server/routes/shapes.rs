//! The original's JSON. Its field names mix MongoDB, Spotify and its own, so
//! they stay out of the types in `shared`.
//!
//! `_id` was a MongoDB id. Here it is the Spotify id for tracks, albums and
//! artists, and the id in PostgreSQL for users and plays.

use serde_json::{Map, Value, json};
use shared::{
    catalog::{Album, Artist, Track, TrackDetails, TrackWithAlbum},
    pages::{AlbumPage, ArtistPage, SearchResults, TrackPage},
    play::{FirstAndLast, HistoryEntry, Play},
    stats::{BestOfHour, BestPeriod, Counted, Item, PerPeriod, Rank, Ranking, Session, TopItem},
    user::{Account, User},
};
use uuid::Uuid;

/// The original also sent the Spotify tokens to the browser and to everyone
/// with a public link. They are left out, and so are their expiry and the time
/// of the last poll.
pub fn user(user: &User) -> Value {
    let settings = &user.settings;
    let mut shape = json!({
        "_id": user.id,
        "id": user.id,
        "username": user.username,
        "admin": user.admin,
        "spotifyId": user.spotify_id,
        "publicToken": user.public_token,
        "settings": {
            "historyLine": settings.history_line,
            "preferredStatsPeriod": settings.preferred_stats_period,
            "nbElements": settings.nb_elements,
            "metricUsed": settings.metric_used,
            "darkMode": settings.dark_mode,
            "blacklistedArtists": settings.blacklisted_artists,
            "dateFormat": settings.date_format,
        },
    });
    if let Some(timezone) = &settings.timezone {
        shape["settings"]["timezone"] = json!(timezone);
    }
    if let Some(at) = user.first_listened_at {
        shape["firstListenedAt"] = time(at);
    }
    shape
}

pub fn account(account: &Account) -> Value {
    let mut shape = json!({
        "id": account.id,
        "username": account.username,
        "admin": account.admin,
    });
    if let Some(at) = account.first_listened_at {
        shape["firstListenedAt"] = time(at);
    }
    shape
}

/// Like JavaScript: always milliseconds.
fn time(at: chrono::DateTime<chrono::Utc>) -> Value {
    json!(at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

pub fn artist(artist: &Artist) -> Value {
    json!({
        "_id": artist.id,
        "id": artist.id,
        "name": artist.name,
        "genres": artist.genres,
        "images": artist.images,
        "external_urls": artist.external_urls,
        "href": artist.href,
        "type": "artist",
        "uri": artist.uri,
    })
}

pub fn album(album: &Album) -> Value {
    json!({
        "_id": album.id,
        "id": album.id,
        "name": album.name,
        "album_type": album.album_type,
        "artists": album.artist_ids,
        "copyrights": album.copyrights,
        "external_urls": album.external_urls,
        "genres": album.genres,
        "href": album.href,
        "images": album.images,
        "release_date": album.release_date,
        "release_date_precision": album.release_date_precision,
        "type": "album",
        "uri": album.uri,
    })
}

pub fn track(track: &Track) -> Value {
    json!({
        "_id": track.id,
        "id": track.id,
        "name": track.name,
        "album": track.album_id,
        "artists": track.artist_ids,
        "disc_number": track.disc_number,
        "duration_ms": track.duration_ms,
        "explicit": track.explicit,
        "external_urls": track.external_urls,
        "href": track.href,
        "is_local": track.is_local,
        "preview_url": track.preview_url,
        "track_number": track.track_number,
        "type": "track",
        "uri": track.uri,
    })
}

/// With the album in place of its id.
pub fn track_with_album(row: &TrackWithAlbum) -> Value {
    let mut shape = track(&row.track);
    shape["album"] = album(&row.album);
    shape
}

/// With the album and artists next to their ids.
fn track_details(details: &TrackDetails) -> Value {
    let mut shape = track(&details.track);
    shape["full_album"] = json!(details.album.as_ref().map(album));
    shape["full_artists"] = details.artists.iter().map(artist).collect();
    shape
}

fn play(user_id: Uuid, play: &Play) -> Value {
    json!({
        "_id": play.id.to_string(),
        "owner": user_id,
        "id": play.track_id,
        "albumId": play.album_id,
        "primaryArtistId": play.primary_artist_id,
        "artistIds": play.artist_ids,
        "durationMs": play.duration_ms,
        "played_at": time(play.played_at),
    })
}

pub fn history_entry(user_id: Uuid, entry: &HistoryEntry) -> Value {
    let mut shape = play(user_id, &entry.play);
    shape["track"] = track_details(&entry.details);
    shape
}

/// `_id` names the period, or is null without a split.
pub fn periods<T>(rows: Vec<PerPeriod<T>>, value: impl Fn(T) -> Value) -> Value {
    rows.into_iter()
        .map(|row| {
            let mut shape = value(row.value);
            shape["_id"] = json!(row.period);
            shape
        })
        .collect()
}

/// Items and their counts in two lists of the same order.
pub fn rankings<T>(
    rows: Vec<PerPeriod<Ranking<T>>>,
    name: &str,
    shape: impl Fn(&T) -> Value,
) -> Value {
    periods(rows, |ranking| {
        let items: Vec<_> = ranking.items.iter().map(|row| shape(&row.item)).collect();
        let counts: Vec<_> = ranking.items.iter().map(|row| row.count).collect();
        json!({ name: items, "counts": counts })
    })
}

/// The original also lists the ids of all tracks played, `trackIds`. Its only
/// use was to count them, which `differents` does.
pub fn top_item(top: &TopItem) -> Value {
    json!({
        "_id": top.id,
        "count": top.count,
        "duration_ms": top.duration_ms,
        "differents": top.differents,
        "total_count": top.total_count,
        "total_duration_ms": top.total_duration_ms,
        "trackId": top.track.id,
        "albumId": top.album.id,
        "primaryArtistId": top.artist.id,
        "track": {
            "_id": top.track.id,
            "id": top.track.id,
            "name": top.track.name,
            "album": top.track.album_id,
            "artists": top.track.artist_ids,
            "duration_ms": top.track.duration_ms,
        },
        "album": {
            "_id": top.album.id,
            "id": top.album.id,
            "name": top.album.name,
            "artists": top.album.artist_ids,
            "images": top.album.images,
        },
        "artist": {
            "_id": top.artist.id,
            "id": top.artist.id,
            "name": top.artist.name,
            "genres": top.artist.genres,
            "images": top.artist.images,
        },
    })
}

pub fn best_of_hour(best: &BestOfHour) -> Value {
    let mut items = Vec::new();
    let mut full_items = Map::new();
    for Counted { item, count } in &best.items {
        let (id, shape) = match item {
            Item::Track(item) => (&item.id, track(item)),
            Item::Album(item) => (&item.id, album(item)),
            Item::Artist(item) => (&item.id, artist(item)),
        };
        items.push(json!({ "itemId": id, "total": count }));
        full_items.insert(id.clone(), shape);
    }
    json!({
        "_id": best.hour,
        "hour": best.hour,
        "total": best.total,
        "items": items,
        "full_items": full_items,
    })
}

pub fn session(user_id: Uuid, session: &Session) -> Value {
    let distance: Vec<_> = session
        .plays
        .iter()
        .map(|entry| json!({ "subtract": entry.gap_ms, "info": play(user_id, &entry.play) }))
        .collect();
    let full_tracks: Map<_, _> = session
        .plays
        .iter()
        .filter_map(|entry| entry.track.as_ref())
        .map(|item| (item.id.clone(), track(item)))
        .collect();
    json!({
        "_id": session.plays.first().map(|entry| entry.play.id.to_string()),
        "sessionLength": session.length_ms,
        "distanceToLast": { "distance": distance },
        "full_tracks": full_tracks,
    })
}

pub fn rank(rank: &Rank) -> Value {
    let results: Vec<_> = rank
        .around
        .iter()
        .map(|item| json!({ "id": item.id, "count": item.count }))
        .collect();
    json!({
        "_id": 1,
        "index": rank.index.unwrap_or(-1),
        "isMax": rank.is_first,
        "isMin": rank.is_last,
        "results": results,
    })
}

fn counted<T>(rows: &[Counted<T>], name: &str, shape: impl Fn(&T) -> (String, Value)) -> Value {
    rows.iter()
        .map(|row| {
            let (id, item) = shape(&row.item);
            json!({ "_id": id, "count": row.count, name: item })
        })
        .collect()
}

fn best_months(rows: &[BestPeriod]) -> Vec<Value> {
    rows.iter()
        .map(|row| json!({ "_id": row.period, "count": row.count, "total": row.total }))
        .collect()
}

fn first_and_last(
    ends: &FirstAndLast<HistoryEntry>,
    shape: impl Fn(&HistoryEntry) -> Value,
) -> Value {
    json!({ "_id": null, "first": shape(&ends.first), "last": shape(&ends.last) })
}

fn never_listened() -> Value {
    json!({ "code": "NEVER_LISTENED" })
}

pub fn artist_page(user_id: Uuid, page: &ArtistPage) -> Value {
    let Some(listening) = &page.listening else {
        return never_listened();
    };
    let end = |entry: &HistoryEntry| {
        let details = &entry.details;
        let mut shape = play(user_id, &entry.play);
        shape["artistInfos"] = json!({ "trackId": details.track.id, "artistId": page.artist.id });
        shape["track"] = track(&details.track);
        shape["track"]["album"] = json!(details.album.as_ref().map(album));
        shape
    };
    let by_hour: Vec<_> = listening
        .by_hour
        .iter()
        .map(|hour| json!({ "_id": hour.hour, "count": hour.count, "duration": hour.duration_ms }))
        .collect();
    let mut top_albums = counted(&listening.top_albums, "album", |item| {
        (item.id.clone(), album(item))
    });
    for row in top_albums.as_array_mut().into_iter().flatten() {
        // A list with one id in the original.
        row["_id"] = json!([row["_id"]]);
    }
    json!({
        "artist": artist(&page.artist),
        "firstLast": first_and_last(&listening.first_and_last, end),
        "mostListened": counted(&listening.top_tracks, "track", |row| {
            (row.track.id.clone(), track_with_album(row))
        }),
        "albumMostListened": top_albums,
        "bestPeriod": best_months(&listening.best_months),
        "total": {
            "_id": 1,
            "count": listening.total.count,
            "differents": listening.total.differents,
        },
        "dayRepartition": by_hour,
    })
}

pub fn album_page(user_id: Uuid, page: &AlbumPage) -> Value {
    let end = |entry: &HistoryEntry| {
        let details = &entry.details;
        let mut shape = play(user_id, &entry.play);
        shape["albumInfos"] = json!({ "trackId": details.track.id, "albumId": page.album.id });
        shape["track"] = track(&details.track);
        shape
    };
    let mut shape = json!({
        "album": album(&page.album),
        "artists": page.artists.iter().map(artist).collect::<Vec<_>>(),
        "tracks": counted(&page.tracks, "track", |item| (item.id.clone(), track(item))),
    });
    if let Some(ends) = &page.first_and_last {
        shape["firstLast"] = first_and_last(ends, end);
    }
    shape
}

pub fn track_page(user_id: Uuid, page: &TrackPage) -> Value {
    let Some(listening) = &page.listening else {
        return never_listened();
    };
    let recent: Vec<_> = listening
        .recent_plays
        .iter()
        .map(|entry| play(user_id, entry))
        .collect();
    json!({
        "track": track(&page.track),
        "artist": page.artist.as_ref().map(artist),
        "album": page.album.as_ref().map(album),
        "bestPeriod": best_months(&listening.best_months),
        "firstLast": first_and_last(&listening.first_and_last, |entry| play(user_id, &entry.play)),
        "recentHistory": recent,
        "total": { "count": listening.count },
    })
}

pub fn search(results: &SearchResults) -> Value {
    let albums: Vec<_> = results
        .albums
        .iter()
        .map(|row| {
            let mut shape = album(&row.album);
            shape["full_artists"] = row.artists.iter().map(artist).collect();
            shape
        })
        .collect();
    json!({
        "artists": results.artists.iter().map(artist).collect::<Vec<_>>(),
        "tracks": results.tracks.iter().map(track_details).collect::<Vec<_>>(),
        "albums": albums,
    })
}
