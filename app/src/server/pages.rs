//! Combines queries for the pages of artists, albums and tracks. Used by both
//! the server functions and the REST routes.

use shared::{
    pages::{AlbumPage, ArtistListening, ArtistPage, SearchResults, TrackListening, TrackPage},
    stats::{ItemKind, Rank},
    user::User,
};
use validator::ValidateLength;

use super::{
    db::{
        catalog, listening,
        stats::{self, Listener},
    },
    state::AppState,
};
use crate::api::ApiError;

const TOP_ITEMS: i64 = 10;

pub async fn artist(state: &AppState, user: &User, id: &str) -> Result<ArtistPage, ApiError> {
    let db = &state.db;
    let artist = catalog::artists(db, &[id.to_owned()])
        .await?
        .remove(id)
        .ok_or(ApiError::NotFound)?;
    let timezone = Listener::new(user, &state.config.timezone).timezone;
    let (first_and_last, top_tracks, top_albums, best_months, total, by_hour) = tokio::try_join!(
        listening::first_and_last(db, user.id, ItemKind::Artist, id),
        listening::top_tracks_of_artist(db, user.id, id, TOP_ITEMS),
        listening::top_albums_of_artist(db, user.id, id, TOP_ITEMS),
        listening::best_months(db, user.id, timezone, ItemKind::Artist, id),
        listening::totals(db, user.id, ItemKind::Artist, id),
        listening::artist_by_hour(db, user.id, timezone, id),
    )?;
    Ok(ArtistPage {
        artist,
        listening: first_and_last.map(|first_and_last| ArtistListening {
            first_and_last,
            top_tracks,
            top_albums,
            best_months,
            total,
            by_hour,
        }),
    })
}

pub async fn album(state: &AppState, user: &User, id: &str) -> Result<AlbumPage, ApiError> {
    let db = &state.db;
    let album = catalog::albums(db, &[id.to_owned()])
        .await?
        .remove(id)
        .ok_or(ApiError::NotFound)?;
    let (mut artists, first_and_last, tracks) = tokio::try_join!(
        catalog::artists(db, &album.artist_ids),
        listening::first_and_last(db, user.id, ItemKind::Album, id),
        listening::tracks_of_album(db, user.id, id),
    )?;
    Ok(AlbumPage {
        artists: album
            .artist_ids
            .iter()
            .filter_map(|id| artists.remove(id))
            .collect(),
        album,
        first_and_last,
        tracks,
    })
}

pub async fn track(state: &AppState, user: &User, id: &str) -> Result<TrackPage, ApiError> {
    let db = &state.db;
    let details = catalog::track_details(db, &[id.to_owned()])
        .await?
        .remove(id)
        .ok_or(ApiError::NotFound)?;
    let timezone = Listener::new(user, &state.config.timezone).timezone;
    let (first_and_last, best_months, recent_plays, total) = tokio::try_join!(
        listening::first_and_last(db, user.id, ItemKind::Track, id),
        listening::best_months(db, user.id, timezone, ItemKind::Track, id),
        listening::recent_plays(db, user.id, id, TOP_ITEMS),
        listening::totals(db, user.id, ItemKind::Track, id),
    )?;
    let primary = details.track.artist_ids.first();
    Ok(TrackPage {
        artist: details
            .artists
            .into_iter()
            .find(|artist| Some(&artist.id) == primary),
        track: details.track,
        album: details.album,
        listening: first_and_last.map(|first_and_last| TrackListening {
            first_and_last,
            best_months,
            recent_plays,
            count: total.count,
        }),
    })
}

/// `None` when the user has not played anything.
pub async fn rank(
    state: &AppState,
    user: &User,
    kind: ItemKind,
    id: &str,
) -> Result<Option<Rank>, ApiError> {
    let ids = [id.to_owned()];
    let known = match kind {
        ItemKind::Track => catalog::tracks(&state.db, &ids).await?.contains_key(id),
        ItemKind::Album => catalog::albums(&state.db, &ids).await?.contains_key(id),
        ItemKind::Artist => catalog::artists(&state.db, &ids).await?.contains_key(id),
    };
    if !known {
        return Err(ApiError::NotFound);
    }
    Ok(stats::rank(&state.db, user.id, kind, id).await?)
}

pub async fn search(state: &AppState, text: &str) -> Result<SearchResults, ApiError> {
    check_search(text)?;
    let db = &state.db;
    let (artists, tracks, albums) = tokio::try_join!(
        catalog::search_artists(db, text),
        catalog::search_tracks(db, text),
        catalog::search_albums(db, text),
    )?;
    Ok(SearchResults {
        artists,
        tracks,
        albums,
    })
}

pub fn check_search(text: &str) -> Result<(), ApiError> {
    if text.validate_length(Some(3), Some(64), None) {
        Ok(())
    } else {
        Err(ApiError::Malformed)
    }
}
