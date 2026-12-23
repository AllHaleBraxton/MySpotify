use leptos::prelude::*;
use leptos_router::hooks::use_navigate;
use shared::user::DarkMode;

use super::{Line, Page, import::Importer};
use crate::{
    api::account,
    components::Card,
    state::state,
    ui::{Select, copy, fetched, storage},
};

#[component]
pub fn AccountSettings() -> impl IntoView {
    let own = !state().is_guest_untracked();
    let cards = vec![
        own.then(|| view! { <AccountInfos /> }.into_any()),
        own.then(|| view! { <SpotifyAccount /> }.into_any()),
        Some(view! { <Theme /> }.into_any()),
        own.then(|| view! { <Sessions /> }.into_any()),
        own.then(|| view! { <Importer /> }.into_any()),
        own.then(|| view! { <PublicLink /> }.into_any()),
    ];
    view! { <Page path="account" cards=cards /> }
}

#[component]
fn AccountInfos() -> impl IntoView {
    let state = state();
    let name = RwSignal::new(String::new());
    let id = move || state.user.read().as_ref().map(|user| user.id.to_string());
    let username = move || state.user.read().as_ref().map(|user| user.username.clone());
    let rename = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let name = name.read_untracked().trim().to_owned();
        if !name.is_empty() {
            state.rename(name);
        }
    };
    view! {
        <Card title="Account infos">
            <Line left="Account ID" right=id />
            <Line left="Account name" right=username />
            <Line
                left="Allow new registrations"
                right=move || state.preferences.read().allow_registrations.to_string()
            />
            <form class="account-infos" on:submit=rename>
                <span class="input input-wide">
                    <input
                        type="text"
                        aria-label="New name of the account"
                        placeholder="Rename account..."
                        prop:value=name
                        on:input:target=move |event| name.set(event.target().value())
                    />
                </span>
                <button type="submit" class="button button-contained">
                    "Change"
                </button>
            </form>
        </Card>
    }
}

/// Appears once Spotify has answered.
#[component]
fn SpotifyAccount() -> impl IntoView {
    let profile = fetched(|| (), |()| account::spotify_account());
    move || {
        profile.ok().map(|profile| {
            view! {
                <Card title="Linked Spotify account">
                    <Line left="Id" right=profile.id />
                    <Line left="Name" right=profile.display_name />
                </Card>
            }
        })
    }
}

#[component]
fn Theme() -> impl IntoView {
    let state = state();
    let options = [
        (DarkMode::Follow, "Follow system theme"),
        (DarkMode::Dark, "Use dark theme"),
        (DarkMode::Light, "Use light theme"),
    ];
    let options: Vec<_> = options.map(|(mode, name)| (mode, name.to_owned())).to_vec();
    let choice = view! {
        <Select
            label="Dark mode type"
            value=Signal::derive(move || state.theme().0)
            options=options
            on_change=move |mode| state.set_dark_mode(mode)
        />
    };
    view! {
        <Card title="Dark mode">
            <Line left="Dark mode type" right=choice />
        </Card>
    }
}

#[component]
fn Sessions() -> impl IntoView {
    let state = state();
    let navigate = use_navigate();
    let end_all = move |_| {
        let navigate = navigate.clone();
        state.change(
            account::log_out_everywhere(),
            "Could not log out everywhere",
            move |()| {
                storage::remember_login(false);
                state.forget_user();
                navigate("/login", Default::default());
            },
        );
    };
    let button = view! {
        <button type="button" class="button" on:click=end_all>
            "Log out everywhere"
        </button>
    };
    // The server answers this address, not the router.
    let link = view! {
        <a class="button button-link" href="/oauth/spotify" rel="external">
            "Relog"
        </a>
    };
    view! {
        <Card title="Miscellaneous">
            <Line left="Relog to Spotify" right=link />
            <Line left="All your devices" right=button />
        </Card>
    }
}

#[component]
fn PublicLink() -> impl IntoView {
    let state = state();
    let link = move || {
        let token = state.user.read().as_ref()?.public_token.clone()?;
        let origin = window().location().origin().unwrap_or_default();
        Some(format!("{origin}/?token={token}"))
    };
    // The address of the server is only known in the browser.
    let shown = RwSignal::new(None::<String>);
    Effect::new(move |_| shown.set(link()));
    let on_copy = move |_| {
        if let Some(link) = shown.get_untracked()
            && copy(&link)
        {
            state.info("Public url copied to clipboard");
        }
    };
    let right = move || match shown.get() {
        Some(link) => view! {
            <button type="button" class="no-button public-token-link" on:click=on_copy>
                <span class="text text-normal">{link}</span>
            </button>
        }
        .into_any(),
        None => "No token generated".into_any(),
    };
    let buttons = view! {
        <div class="public-token-row">
            <button type="button" class="button" on:click=move |_| state.generate_public_token()>
                "Generate"
            </button>
            <button type="button" class="button" on:click=move |_| state.delete_public_token()>
                "Delete Token"
            </button>
        </div>
    };
    view! {
        <Card title="Public token">
            <div class="text text-normal public-token-disclaimer">
                "The generated url will allow anyone with it to view your stats indefinitely. The user won't be able to execute any action that modifies your account. Regenerating it will cause the older link to be deprecated instantly. You can also share the page you're currently viewing using the "
                <code>"Share this page"</code> " button on the side."
            </div>
            <Line left="Your public token" right=right />
            <Line left="Regenerate" right=buttons />
        </Card>
    }
}
