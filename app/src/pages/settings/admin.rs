use leptos::prelude::*;
use leptos_router::components::Redirect;
use uuid::Uuid;

use super::{Line, Page};
use crate::{components::Card, state::state, ui::Dialog};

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
