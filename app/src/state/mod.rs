//! What the whole application knows, whatever page is open. Replaces the
//! original's Redux store.

mod imports;
mod interval;
mod messages;
mod people;
mod playlists;
mod session;
mod shortcuts;
mod snapshot;
mod updates;

use leptos::{prelude::*, task::spawn_local};
use shared::{import::ImportJob, playlist::Playlist, user::Account, user::GlobalPreferences};

pub use self::{
    interval::{IntervalChoice, ResolvedInterval},
    messages::{Level, Message},
    playlists::PlaylistDraft,
    session::Theme,
    shortcuts::{is_mac, on_shortcut},
    snapshot::Snapshot,
};
use crate::api::{Answer, ApiError, PublicToken};
use shared::user::User;

/// Prefix of the query fields that hold the interval of a shared link.
pub const SHARED_INTERVAL: &str = "g";

#[derive(Clone, Copy)]
pub struct State {
    pub user: RwSignal<Option<User>>,
    /// Kept only here, so that it is gone after a reload.
    token: RwSignal<PublicToken>,
    pub accounts: RwSignal<Vec<Account>>,
    pub preferences: RwSignal<GlobalPreferences>,
    pub interval: RwSignal<IntervalChoice>,
    /// Counts up when an open page should show newer plays.
    updates: RwSignal<u32>,
    /// Decides whether the menu shows Wrapped.
    pub wrapped_year: RwSignal<Option<i32>>,
    pub message: RwSignal<Option<Message>>,
    pub imports: RwSignal<Option<Vec<ImportJob>>>,
    /// Why the list of imports could not be loaded.
    pub imports_error: RwSignal<Option<ApiError>>,
    pub playlists: RwSignal<Option<Vec<Playlist>>>,
    /// Tracks for which the playlist dialog is open.
    pub playlist_draft: RwSignal<Option<PlaylistDraft>>,
    pub drawer_open: RwSignal<bool>,
    pub search_open: RwSignal<bool>,
}

impl State {
    /// The first values come from the server, so the first page is complete
    /// before any request is made.
    pub fn provide(snapshot: Snapshot) -> Self {
        let state = Self {
            user: RwSignal::new(snapshot.user),
            token: RwSignal::new(snapshot.token),
            accounts: RwSignal::new(snapshot.accounts),
            preferences: RwSignal::new(snapshot.preferences),
            interval: RwSignal::new(snapshot.interval),
            updates: RwSignal::new(0),
            wrapped_year: RwSignal::new(snapshot.wrapped_year),
            message: RwSignal::new(None),
            imports: RwSignal::new(None),
            imports_error: RwSignal::new(None),
            playlists: RwSignal::new(None),
            playlist_draft: RwSignal::new(None),
            drawer_open: RwSignal::new(false),
            search_open: RwSignal::new(false),
        };
        provide_context(state);
        state
    }

    /// Notices when the session has ended, which leads to the login page.
    pub fn check<T>(self, answer: &Answer<T>) {
        if matches!(answer, Err(ApiError::NotLogged)) {
            self.user.set(None);
        }
    }

    /// Makes a change on the server. If it fails, the user reads `failed`.
    pub fn change<T: 'static>(
        self,
        work: impl Future<Output = Answer<T>> + 'static,
        failed: impl Into<String> + 'static,
        done: impl FnOnce(T) + 'static,
    ) {
        spawn_local(async move {
            let answer = work.await;
            self.check(&answer);
            match answer {
                Ok(value) => done(value),
                Err(_) => self.error(failed),
            }
        });
    }
}

/// Components call this while they are being created.
pub fn state() -> State {
    expect_context()
}
