//! Artists, albums, tracks and the search.

use leptos::{prelude::*, server_fn::codec::Json};
use shared::{
    catalog::{Album, Artist, Track},
    pages::{AlbumPage, ArtistPage, SearchResults, TrackPage},
    stats::{ItemKind, Rank},
};

use super::{Answer, PublicToken};
#[cfg(feature = "ssr")]
use crate::server::{call::answer, db::catalog, pages};

/// In the order of `ids`. Unknown ids are left out.
#[server(input = Json)]
pub async fn artists(token: PublicToken, ids: Vec<String>) -> Answer<Vec<Artist>> {
    answer(async |call| {
        call.guest(token).await?;
        let mut found = catalog::artists(&call.state.db, &ids).await?;
        Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
    })
    .await
}

#[server(input = Json)]
pub async fn albums(token: PublicToken, ids: Vec<String>) -> Answer<Vec<Album>> {
    answer(async |call| {
        call.guest(token).await?;
        let mut found = catalog::albums(&call.state.db, &ids).await?;
        Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
    })
    .await
}

#[server(input = Json)]
pub async fn tracks(token: PublicToken, ids: Vec<String>) -> Answer<Vec<Track>> {
    answer(async |call| {
        call.guest(token).await?;
        let mut found = catalog::tracks(&call.state.db, &ids).await?;
        Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
    })
    .await
}

#[server(input = Json)]
pub async fn load_artist(token: PublicToken, id: String) -> Answer<ArtistPage> {
    answer(async |call| {
        let user = call.guest(token).await?;
        pages::artist(&call.state, &user, &id).await
    })
    .await
}

#[server(input = Json)]
pub async fn load_album(token: PublicToken, id: String) -> Answer<AlbumPage> {
    answer(async |call| {
        let user = call.guest(token).await?;
        pages::album(&call.state, &user, &id).await
    })
    .await
}

#[server(input = Json)]
pub async fn load_track(token: PublicToken, id: String) -> Answer<TrackPage> {
    answer(async |call| {
        let user = call.guest(token).await?;
        pages::track(&call.state, &user, &id).await
    })
    .await
}

/// Where an item stands among everything the user played. `None` when that is
/// nothing.
#[server(input = Json)]
pub async fn rank_of(token: PublicToken, kind: ItemKind, id: String) -> Answer<Option<Rank>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        pages::rank(&call.state, &user, kind, &id).await
    })
    .await
}

#[server(input = Json)]
pub async fn search(token: PublicToken, text: String) -> Answer<SearchResults> {
    answer(async |call| {
        call.guest(token).await?;
        pages::search(&call.state, &text).await
    })
    .await
}
