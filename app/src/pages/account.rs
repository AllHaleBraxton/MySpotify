//! Logging in and out.

use leptos::{prelude::*, task::spawn_local};
use leptos_router::{
    components::Redirect,
    hooks::{use_navigate, use_query_map},
};

use crate::{
    api::account,
    state::state,
    ui::{Checkbox, Spinner, storage},
};

/// Leaves the application, so it is not a page of it.
const SPOTIFY_LOGIN: &str = "/oauth/spotify";

/// `wait` is in minutes, when Spotify allows no requests for now.
fn failure_message(wait: Option<u32>) -> String {
    let Some(minutes) = wait else {
        return "The login was not completed. Please try again.".to_owned();
    };
    let time = match (minutes / 60, minutes % 60) {
        (0, 1) => "1 minute".to_owned(),
        (0, minutes) => format!("{minutes} minutes"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    };
    format!("Spotify allows this app no more logins for now. Please try again in {time}.")
}

#[component]
pub fn Login() -> impl IntoView {
    let state = state();
    let remember = RwSignal::new(false);
    // The server adds this when somebody comes back from Spotify without a login.
    let (failed, wait) = use_query_map().with_untracked(|query| {
        let wait = query.get("wait").and_then(|minutes| minutes.parse().ok());
        (query.get("failed").is_some(), wait)
    });
    Effect::new(move |_| {
        if state.user.read_untracked().is_none() && storage::remembers_login() {
            remember.set(true);
            // Or "Cancel" would lead straight back to Spotify.
            if !failed {
                let _ = window().location().set_href(SPOTIFY_LOGIN);
            }
        }
    });
    let set_remember = move |checked| {
        remember.set(checked);
        storage::remember_login(checked);
    };
    view! {
        <Show when=move || state.user.read().is_some()>
            <Redirect path="/" />
        </Show>
        <div class="account">
            <h1 class="text text-title account-title">"Login"</h1>
            <span class="text text-big account-welcome">
                "To access your personal dashboard, please login with your account"
            </span>
            {failed
                .then(|| {
                    view! {
                        <p class="text text-normal account-failed" role="alert">
                            {failure_message(wait)}
                        </p>
                    }
                })}
            <div>
                <a class="account-link" href=SPOTIFY_LOGIN rel="external">
                    "Login"
                </a>
            </div>
            <div>
                <label class="account-remember-me">
                    <Checkbox checked=remember on_change=set_remember />
                    <span class="text text-normal">"Remember me"</span>
                </label>
            </div>
        </div>
    }
}

#[component]
pub fn Logout() -> impl IntoView {
    let state = state();
    let navigate = use_navigate();
    Effect::new(move |_| {
        let navigate = navigate.clone();
        spawn_local(async move {
            storage::remember_login(false);
            if account::log_out().await.is_err() {
                state.error("Could not log out, the server cannot be reached");
                return;
            }
            state.forget_user();
            navigate("/login", Default::default());
        });
    });
    view! {
        <div>
            <h3 class="text text-big">"You are being logged out"</h3>
            <Spinner />
        </div>
    }
}

#[component]
pub fn RegistrationsDisabled() -> impl IntoView {
    view! {
        <div class="error">
            <h1 class="text text-title">"Registrations are disabled"</h1>
            <span class="text text-normal error-explain">
                "Cannot register any new account for the moment. Any admin account on this installation can enable the registrations back."
            </span>
        </div>
    }
}
