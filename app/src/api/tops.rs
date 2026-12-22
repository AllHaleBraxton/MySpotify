//! Rankings over a whole interval.

use leptos::{prelude::*, server_fn::codec::Json};
use shared::stats::{BestOfHour, Interval, ItemKind, Session, TopItem};

use super::{Answer, PublicToken};
#[cfg(feature = "ssr")]
use {
    super::ApiError,
    crate::server::{
        call::answer,
        db::stats::{self, Listener},
    },
};

/// At most 30 at a time.
#[server(input = Json)]
pub async fn top(
    token: PublicToken,
    interval: Interval,
    kind: ItemKind,
    offset: i64,
    limit: i64,
) -> Answer<Vec<TopItem>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        if offset < 0 || !(1..=30).contains(&limit) {
            return Err(ApiError::Malformed);
        }
        let listener = Listener::new(&user, &call.state.config.timezone);
        Ok(stats::top(&call.state.db, listener, interval, kind, offset, limit).await?)
    })
    .await
}

/// The favorites of each hour of the day.
#[server(input = Json)]
pub async fn best_by_hour(
    token: PublicToken,
    interval: Interval,
    kind: ItemKind,
) -> Answer<Vec<BestOfHour>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let listener = Listener::new(&user, &call.state.config.timezone);
        Ok(stats::best_of_hour(&call.state.db, listener, interval, kind).await?)
    })
    .await
}

#[server(input = Json)]
pub async fn longest_sessions(token: PublicToken, interval: Interval) -> Answer<Vec<Session>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        Ok(stats::longest_sessions(&call.state.db, user.id, interval).await?)
    })
    .await
}
