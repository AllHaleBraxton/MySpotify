use leptos::{prelude::*, server_fn::codec::Json};
use shared::playlist::{Playlist, PlaylistRequest};

use super::Answer;
#[cfg(feature = "ssr")]
use crate::server::{call::answer, playlists as service};

/// The Spotify playlists that the user owns.
#[server(input = Json)]
pub async fn playlists() -> Answer<Vec<Playlist>> {
    answer(async |call| {
        let user = call.user().await?;
        service::list(&call.state, &user).await
    })
    .await
}

/// Adds tracks to a new or existing playlist.
#[server(input = Json)]
pub async fn fill_playlist(request: PlaylistRequest) -> Answer<()> {
    answer(async |call| {
        let user = call.user().await?;
        service::fill(&call.state, &user, request).await
    })
    .await
}
