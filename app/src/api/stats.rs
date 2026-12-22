//! Statistics per period.

use leptos::{prelude::*, server_fn::codec::Json};
use shared::{
    catalog::{Artist, TrackWithAlbum},
    play::HistoryEntry,
    stats::{
        AverageReleaseYear, Featurings, HourCount, Interval, PerPeriod, Ranking, SongCount,
        TimeListened, TimeSplit,
    },
};

use super::{Answer, PublicToken};
#[cfg(feature = "ssr")]
use {
    super::ApiError,
    crate::server::{
        call::answer,
        db::{
            plays,
            stats::{self, Listener},
        },
    },
};

/// Plays, newest first. At most 20 at a time.
#[server(input = Json)]
pub async fn history(
    token: PublicToken,
    interval: Option<Interval>,
    offset: i64,
    limit: i64,
) -> Answer<Vec<HistoryEntry>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        if offset < 0 || !(1..=20).contains(&limit) {
            return Err(ApiError::Malformed);
        }
        Ok(plays::history(&call.state.db, user.id, interval, offset, limit).await?)
    })
    .await
}

/// The most played songs of each period.
#[server(input = Json)]
pub async fn most_listened_songs(
    token: PublicToken,
    interval: Interval,
    split: TimeSplit,
) -> Answer<Vec<PerPeriod<Ranking<TrackWithAlbum>>>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let listener = Listener::new(&user, &call.state.config.timezone);
        Ok(stats::most_listened_songs(&call.state.db, listener, interval, split).await?)
    })
    .await
}

/// The most played artists of each period.
#[server(input = Json)]
pub async fn most_listened_artists(
    token: PublicToken,
    interval: Interval,
    split: TimeSplit,
) -> Answer<Vec<PerPeriod<Ranking<Artist>>>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let listener = Listener::new(&user, &call.state.config.timezone);
        Ok(stats::most_listened_artists(&call.state.db, listener, interval, split).await?)
    })
    .await
}

/// All artists played in each period.
#[server(input = Json)]
pub async fn different_artists(
    token: PublicToken,
    interval: Interval,
    split: TimeSplit,
) -> Answer<Vec<PerPeriod<Ranking<Artist>>>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let listener = Listener::new(&user, &call.state.config.timezone);
        Ok(stats::different_artists(&call.state.db, listener, interval, split).await?)
    })
    .await
}

/// How many songs were played.
#[server(input = Json)]
pub async fn songs_per(
    token: PublicToken,
    interval: Interval,
    split: TimeSplit,
) -> Answer<Vec<PerPeriod<SongCount>>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let listener = Listener::new(&user, &call.state.config.timezone);
        Ok(stats::songs_per(&call.state.db, listener, interval, split).await?)
    })
    .await
}

/// How long the user listened.
#[server(input = Json)]
pub async fn time_per(
    token: PublicToken,
    interval: Interval,
    split: TimeSplit,
) -> Answer<Vec<PerPeriod<TimeListened>>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let listener = Listener::new(&user, &call.state.config.timezone);
        Ok(stats::time_per(&call.state.db, listener, interval, split).await?)
    })
    .await
}

/// How old the albums are.
#[server(input = Json)]
pub async fn release_years(
    token: PublicToken,
    interval: Interval,
    split: TimeSplit,
) -> Answer<Vec<PerPeriod<AverageReleaseYear>>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let listener = Listener::new(&user, &call.state.config.timezone);
        Ok(stats::average_release_year(&call.state.db, listener, interval, split).await?)
    })
    .await
}

/// How many artists perform on the songs.
#[server(input = Json)]
pub async fn artists_per_song(
    token: PublicToken,
    interval: Interval,
    split: TimeSplit,
) -> Answer<Vec<PerPeriod<Featurings>>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let listener = Listener::new(&user, &call.state.config.timezone);
        Ok(stats::featurings(&call.state.db, listener, interval, split).await?)
    })
    .await
}

/// How the plays spread over the day.
#[server(input = Json)]
pub async fn by_hour(token: PublicToken, interval: Interval) -> Answer<Vec<HourCount>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let listener = Listener::new(&user, &call.state.config.timezone);
        Ok(stats::by_hour(&call.state.db, listener, interval).await?)
    })
    .await
}
