//! What a page starts with. The server loads it with each page, and the
//! browser takes it over, so both draw the same first view.

use serde::{Deserialize, Serialize};
use shared::user::{Account, GlobalPreferences, User};

use super::IntervalChoice;
use crate::api::PublicToken;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// `None` when nobody is logged in and there is no valid public link.
    pub user: Option<User>,
    /// The token of the public link that the visitor came with.
    pub token: PublicToken,
    pub accounts: Vec<Account>,
    pub preferences: GlobalPreferences,
    pub interval: IntervalChoice,
    /// The year that Wrapped is about, in the months in which it is shown.
    pub wrapped_year: Option<i32>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            user: None,
            token: None,
            accounts: Vec::new(),
            preferences: GlobalPreferences {
                allow_registrations: true,
                allow_affinity: true,
            },
            interval: IntervalChoice::default(),
            wrapped_year: None,
        }
    }
}

#[cfg(feature = "ssr")]
impl Snapshot {
    /// What `server::snapshot` loaded for the current request.
    pub fn of_request() -> Self {
        use axum::http::request::Parts;
        leptos::context::use_context::<Parts>()
            .and_then(|parts| parts.extensions.get::<Self>().cloned())
            .unwrap_or_default()
    }

    pub fn with_interval_of(mut self, query: impl Fn(&str) -> Option<String>) -> Self {
        self.interval = IntervalChoice::from_query(super::SHARED_INTERVAL, query);
        self
    }
}
