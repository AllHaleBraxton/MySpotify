use leptos::{prelude::*, server_fn::codec::Json};

use super::Answer;
#[cfg(feature = "ssr")]
use crate::server::call::answer;

/// Plays a track on the user's active Spotify device.
#[server(input = Json)]
pub async fn play(track_id: String) -> Answer<()> {
    answer(async |call| {
        let user = call.user().await?;
        let client = call.state.spotify.as_user(&call.state.db, user.id);
        Ok(client.play(&track_id).await?)
    })
    .await
}
