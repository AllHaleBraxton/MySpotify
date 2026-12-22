//! What several users have in common. An admin can turn this off.

use leptos::{prelude::*, server_fn::codec::Json};
use shared::{
    catalog::Artist,
    stats::{Affinity, AffinityAlbum, AffinityMode, AffinityTrack, Interval},
};
use uuid::Uuid;

use super::Answer;
#[cfg(feature = "ssr")]
use {
    super::ApiError,
    crate::server::{
        auth,
        call::{Call, answer},
        db::affinity,
    },
};

#[cfg(feature = "ssr")]
const LENGTH: i64 = 50;

#[server(input = Json)]
pub async fn affinity_tracks(
    user_ids: Vec<Uuid>,
    interval: Interval,
    mode: AffinityMode,
) -> Answer<Vec<Affinity<AffinityTrack>>> {
    answer(async |call| {
        check(call, &user_ids).await?;
        Ok(affinity::tracks(&call.state.db, &user_ids, interval, mode, LENGTH).await?)
    })
    .await
}

#[server(input = Json)]
pub async fn affinity_albums(
    user_ids: Vec<Uuid>,
    interval: Interval,
    mode: AffinityMode,
) -> Answer<Vec<Affinity<AffinityAlbum>>> {
    answer(async |call| {
        check(call, &user_ids).await?;
        Ok(affinity::albums(&call.state.db, &user_ids, interval, mode, LENGTH).await?)
    })
    .await
}

#[server(input = Json)]
pub async fn affinity_artists(
    user_ids: Vec<Uuid>,
    interval: Interval,
    mode: AffinityMode,
) -> Answer<Vec<Affinity<Artist>>> {
    answer(async |call| {
        check(call, &user_ids).await?;
        Ok(affinity::artists(&call.state.db, &user_ids, interval, mode, LENGTH).await?)
    })
    .await
}

#[cfg(feature = "ssr")]
async fn check(call: &Call, user_ids: &[Uuid]) -> Result<(), ApiError> {
    call.user().await?;
    auth::require_affinity(&call.state).await?;
    if user_ids.is_empty() {
        return Err(ApiError::Malformed);
    }
    Ok(())
}
