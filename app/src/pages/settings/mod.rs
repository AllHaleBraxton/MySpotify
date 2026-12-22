//! Settings of the account and, for admins, of the whole instance.

mod account;
mod admin;
mod import;
mod locales;
mod statistics;

use leptos::prelude::*;

pub use self::{account::AccountSettings, admin::AdminSettings, statistics::StatisticsSettings};
use crate::{components::Header, state::state};

/// The frame around each group of settings.
#[component]
fn Page(
    /// The last part of its address
    path: &'static str,
    /// `None` keeps the other cards in their columns.
    cards: Vec<Option<AnyView>>,
) -> impl IntoView {
    let state = state();
    let is_guest = state.is_guest_untracked();
    let is_admin = move || !is_guest && state.user.read().as_ref().is_some_and(|user| user.admin);
    let tab = move |other: &'static str, label: &'static str| {
        view! {
            <a
                class="tab buttons-header-item"
                href=format!("/settings/{other}")
                aria-current=(other == path).then_some("page")
            >
                {label}
            </a>
        }
    };
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for (index, card) in cards.into_iter().enumerate() {
        let column = if index % 2 == 0 {
            &mut left
        } else {
            &mut right
        };
        // Narrow windows have a single column, in the order of the list.
        column.push(card.map(|card| view! { <div style:order=index.to_string()>{card}</div> }));
    }
    view! {
        <Header
            title="Settings"
            subtitle="Here are the settings for Your Spotify, anyone with an account can access this page"
            hide_interval=true
        />
        <nav class="tabs buttons-header-tabs">
            {tab("account", "Account")}
            {(!is_guest).then(|| tab("statistics", "Statistics"))}
            <Show when=is_admin>{tab("admin", "Admin")}</Show>
        </nav>
        <div class="settings-content">
            <div class="masonry">
                <div class="masonry-column">{left}</div>
                <div class="masonry-column">{right}</div>
            </div>
        </div>
    }
}

/// A name and its value or control.
#[component]
fn Line<L, R>(left: L, right: R) -> impl IntoView
where
    L: IntoView,
    R: IntoView,
{
    view! {
        <div class="setting-line">
            <strong class="text text-normal">{left}</strong>
            <span class="text text-normal">{right}</span>
        </div>
    }
}
