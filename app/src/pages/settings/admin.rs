use leptos::prelude::*;
use leptos_router::components::Redirect;
use shared::user::Account;
use uuid::Uuid;

use super::{Line, Page};
use crate::{
    components::Card,
    state::state,
    ui::{Dialog, Select},
};

/// The server checks each change as well.
#[component]
pub fn AdminSettings() -> impl IntoView {
    let state = state();
    let is_admin = Memo::new(move |_| {
        !state.is_guest_untracked() && state.user.read().as_ref().is_some_and(|user| user.admin)
    });
    let page = || {
        let cards = vec![
            Some(view! { <SetAdmin /> }.into_any()),
            Some(view! { <MergeAccounts /> }.into_any()),
            Some(view! { <DeleteUsers /> }.into_any()),
            Some(view! { <Registrations /> }.into_any()),
            Some(view! { <AffinityFeature /> }.into_any()),
        ];
        view! { <Page path="admin" cards=cards /> }
    };
    view! {
        <Show when=move || is_admin.get() fallback=|| view! { <Redirect path="/settings/account" /> }>
            {page()}
        </Show>
    }
}

#[component]
fn SetAdmin() -> impl IntoView {
    let state = state();
    let lines = move || {
        let lines = state.accounts.get().into_iter().map(|account| {
            let button = view! {
                <button
                    type="button"
                    class="button"
                    on:click=move |_| state.set_admin(account.id, !account.admin)
                >
                    {if account.admin { "Unset admin" } else { "Set admin" }}
                </button>
            };
            view! { <Line left=account.username right=button /> }
        });
        lines.collect_view()
    };
    view! { <Card title="Set admin status">{lines}</Card> }
}

/// Two accounts of one person often have the same name, so the first play is
/// shown as well.
fn describe(account: &Account, mine: bool) -> String {
    let mine = if mine { ", you" } else { "" };
    let since = match account.first_listened_at {
        Some(first) => format!("since {}", first.format("%Y-%m-%d")),
        None => "no plays".to_owned(),
    };
    format!("{} ({since}{mine})", account.username)
}

#[component]
fn MergeAccounts() -> impl IntoView {
    let state = state();
    let open = RwSignal::new(false);
    let from = RwSignal::new(None::<Uuid>);
    let into = RwSignal::new(None::<Uuid>);
    let me = Memo::new(move |_| state.user.read().as_ref().map(|user| user.id));
    // Your own account, unless another one is chosen.
    let target = Memo::new(move |_| into.get().or(me.get()));
    let options = move |with_me: bool| {
        let mut options = vec![(None, "Choose an account".to_owned())];
        for account in state.accounts.read().iter() {
            let mine = me.get() == Some(account.id);
            if with_me || !mine {
                options.push((Some(account.id), describe(account, mine)));
            }
        }
        options
    };
    let ready =
        move || from.get().is_some() && target.get().is_some() && from.get() != target.get();
    let merge = move |_| {
        open.set(false);
        if let (Some(old), Some(kept)) = (from.get_untracked(), target.get_untracked()) {
            from.set(None);
            state.merge_accounts(old, kept);
        }
    };
    view! {
        <Card title="Merge accounts">
            <span class="text text-normal">
                "Moves the history of one account into another and deletes the emptied account. Use this if someone has two accounts, for example after an import."
            </span>
            <Select
                label="Move the history of"
                outlined=true
                class="merge-select"
                value=from
                options=Signal::derive(move || options(false))
                on_change=move |chosen| from.set(chosen)
            />
            <Select
                label="Into"
                outlined=true
                class="merge-select"
                value=target
                options=Signal::derive(move || options(true))
                on_change=move |chosen| into.set(chosen)
            />
            <div class="merge-button">
                <button
                    type="button"
                    class="button button-contained"
                    disabled=move || !ready()
                    on:click=move |_| open.set(true)
                >
                    "Merge"
                </button>
            </div>
            <Dialog
                title="Are you sure you want to merge these accounts?"
                open=open
                on_close=move |()| open.set(false)
            >
                "The first account will be deleted after its history was moved. Its settings are not moved. This cannot be undone."
                <div class="delete-user-button">
                    <button type="button" class="button button-contained button-danger" on:click=merge>
                        "Merge permanently"
                    </button>
                </div>
            </Dialog>
        </Card>
    }
}

#[component]
fn DeleteUsers() -> impl IntoView {
    let state = state();
    let open = RwSignal::new(false);
    let asked = RwSignal::new(None::<Uuid>);
    let delete = move |_| {
        open.set(false);
        if let Some(id) = asked.get_untracked() {
            state.delete_account(id);
        }
    };
    let lines = move || {
        let lines = state.accounts.get().into_iter().map(|account| {
            let ask = move |_| {
                asked.set(Some(account.id));
                open.set(true);
            };
            let button = view! {
                <button type="button" class="button" on:click=ask>
                    "Delete"
                </button>
            };
            view! { <Line left=account.username right=button /> }
        });
        lines.collect_view()
    };
    view! {
        <Card title="Delete users">
            <Dialog
                title="Are you sure you want to delete this user?"
                open=open
                on_close=move |()| open.set(false)
            >
                "This will delete every data of this user, including its history. There is no way to retrieve its data afterward."
                <div class="delete-user-button">
                    <button type="button" class="button button-contained button-danger" on:click=delete>
                        "Delete permanently"
                    </button>
                </div>
            </Dialog>
            {lines}
        </Card>
    }
}

#[component]
fn YesOrNo(
    #[prop(into)] value: Signal<bool>,
    #[prop(into)] on_change: Callback<bool>,
) -> impl IntoView {
    view! {
        <button
            type="button"
            class="button"
            aria-pressed=move || value.get().to_string()
            on:click=move |_| on_change.run(!value.get_untracked())
        >
            {move || if value.get() { "YES" } else { "NO" }}
        </button>
    }
}

#[component]
fn Registrations() -> impl IntoView {
    let state = state();
    let choice = view! {
        <YesOrNo
            value=Signal::derive(move || state.preferences.read().allow_registrations)
            on_change=move |allowed| state.allow_registrations(allowed)
        />
    };
    view! {
        <Card title="Allow registrations">
            <Line left="Allow new registrations" right=choice />
        </Card>
    }
}

#[component]
fn AffinityFeature() -> impl IntoView {
    let state = state();
    let choice = view! {
        <YesOrNo
            value=Signal::derive(move || state.preferences.read().allow_affinity)
            on_change=move |allowed| state.allow_affinity(allowed)
        />
    };
    view! {
        <Card title="Affinity">
            <Line left="Enable affinity feature" right=choice />
        </Card>
    }
}
