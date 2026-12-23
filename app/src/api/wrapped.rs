//! Wrapped, the look back at a year.

use leptos::{prelude::*, server_fn::codec::Json};
use shared::wrapped::{Wrapped, YearTops};

use super::{Answer, PublicToken};
#[cfg(feature = "ssr")]
use {
    super::ApiError,
    crate::server::{call::answer, db::stats::Listener, wrapped},
};

/// `None` in the months in which Wrapped is not shown. The server chooses the
/// year.
#[server(input = Json)]
pub async fn load_wrapped(token: PublicToken) -> Answer<Option<Wrapped>> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let (db, timezone) = (&call.state.db, &call.state.config.timezone);
        Ok(match wrapped::year_shown(db, &user, timezone).await? {
            Some(year) => Some(wrapped::load(db, Listener::new(&user, timezone), year).await?),
            None => None,
        })
    })
    .await
}

/// The rankings of the year of Wrapped, or of a year before it. Like Wrapped,
/// only in the months in which it is shown.
#[server(input = Json)]
pub async fn load_year_tops(token: PublicToken, year: i32) -> Answer<YearTops> {
    answer(async |call| {
        let user = call.guest(token).await?;
        let (db, timezone) = (&call.state.db, &call.state.config.timezone);
        let shown = wrapped::year_shown(db, &user, timezone)
            .await?
            .ok_or(ApiError::NotFound)?;
        // PostgreSQL fails for years that it does not know.
        if !(1900..=shown).contains(&year) {
            return Err(ApiError::Malformed);
        }
        Ok(wrapped::year_tops(db, Listener::new(&user, timezone), year).await?)
    })
    .await
}
