//! The frame around all pages.

use leptos::prelude::*;
use leptos_router::hooks::{use_location, use_navigate};
use shared::stats::ItemKind;

use super::{links::path_to, search::Search, sider::Sider};
use crate::{
    state::{on_shortcut, state},
    ui::Modal,
};

const WITHOUT_SIDER: [&str; 2] = ["/login", "/register"];

/// In windows of at most 900 px, the sider moves into a drawer. The stylesheet
/// decides that, so it is right before any script runs.
#[component]
pub fn Layout(children: Children) -> impl IntoView {
    let state = state();
    let path = use_location().pathname;
    let with_sider = Memo::new(move |_| !WITHOUT_SIDER.contains(&path.read().as_str()));
    let logged_in = Memo::new(move |_| state.user.read().is_some());
    let shows_sider = Memo::new(move |_| with_sider.get() && logged_in.get());

    on_shortcut('k', move || {
        if shows_sider.get_untracked() {
            state.search_open.set(true);
        }
    });
    let navigate = use_navigate();
    let go_to = Callback::new(move |(kind, id, _): (ItemKind, String, String)| {
        state.drawer_open.set(false);
        navigate(&path_to(kind, &id), Default::default());
    });

    view! {
        <div class="layout">
            <Modal
                open=Signal::derive(move || shows_sider.get() && state.drawer_open.get())
                on_close=move |()| state.drawer_open.set(false)
                class="drawer"
                label=Some("Menu".to_owned())
            >
                <Sider drawer=true />
            </Modal>
            <Show when=move || shows_sider.get()>
                <section class="layout-sider">
                    <Sider />
                </section>
                <Search
                    open=state.search_open
                    kinds=&[ItemKind::Track, ItemKind::Artist, ItemKind::Album]
                    on_pick=go_to
                />
            </Show>
            <section class="layout-content" class:layout-contentdrawer=move || with_sider.get()>
                <Show when=move || state.is_guest()>
                    <div class="layout-publictoken">
                        <span class="text text-normal">"You are viewing as guest"</span>
                    </div>
                </Show>
                {children()}
            </section>
        </div>
    }
}
