//! The black bar with the links to all pages.

use leptos::prelude::*;
use leptos_router::hooks::use_location;

use crate::{
    api::admin,
    state::{SHARED_INTERVAL, State, state},
    ui::{Hint, Icon, IconSize, Svg, copy},
};

const RELEASES: &str = "https://github.com/AllHaleBraxton/MySpotify/releases";

struct Link {
    label: &'static str,
    /// `None` copies a link to the current page.
    path: Option<&'static str>,
    icon: Icon,
    active_icon: Icon,
}

const fn link(label: &'static str, path: &'static str, icon: Icon, active_icon: Icon) -> Link {
    Link {
        label,
        path: Some(path),
        icon,
        active_icon,
    }
}

const GENERAL: &[Link] = &[
    link("Home", "/", Icon::HomeOutlined, Icon::Home),
    link(
        "Longest sessions",
        "/sessions",
        Icon::SpeedOutlined,
        Icon::Speed,
    ),
    link("All stats", "/all", Icon::Bars, Icon::Bars),
];
const TOPS: &[Link] = &[
    link("Top songs", "/top/songs", Icon::NoteOutlined, Icon::Note),
    link(
        "Top artists",
        "/top/artists",
        Icon::PersonOutlined,
        Icon::Person,
    ),
    link(
        "Top albums",
        "/top/albums",
        Icon::AlbumOutlined,
        Icon::Album,
    ),
];
/// Only in some months, see `shared::wrapped`.
const YEAR: &[Link] = &[link("Wrapped", "/wrapped", Icon::Sparkles, Icon::Sparkles)];
const PEOPLE: &[Link] = &[link(
    "Affinity",
    "/collaborative/affinity",
    Icon::NoteOutlined,
    Icon::Note,
)];
const SETTINGS: &[Link] = &[
    Link {
        label: "Share this page",
        path: None,
        icon: Icon::ShareOutlined,
        active_icon: Icon::Share,
    },
    link(
        "Settings",
        "/settings/account",
        Icon::SettingsOutlined,
        Icon::Settings,
    ),
    link("Logout", "/logout", Icon::Leave, Icon::Leave),
];

#[component]
pub fn Sider(#[prop(optional)] drawer: bool) -> impl IntoView {
    let state = state();
    let close_drawer = move |_| state.drawer_open.set(false);
    let with_people =
        Memo::new(move |_| state.preferences.read().allow_affinity && !state.is_guest());
    view! {
        <div class="sider" class:sider-drawer=drawer>
            <div class="sider-heading">
                <div class="sider-title">
                    <a href="/" on:click=close_drawer>
                        <h1 class="text-on-dark text-title">"Your Spotify"</h1>
                    </a>
                </div>
            </div>
            <button
                type="button"
                class="sider-search-input"
                on:click=move |_| state.search_open.set(true)
            >
                "Search..."
                <span class="shortcut-absolute">
                    <span class="shortcut">
                        <span class="text-on-dark text-small">{shortcut_name()}</span>
                    </span>
                </span>
            </button>
            <nav>
                <Category label="General" links=GENERAL />
                <Show when=move || state.wrapped_year.read().is_some()>
                    <Category label="Your year" links=YEAR />
                </Show>
                <Category label="Tops" links=TOPS />
                <Show when=move || with_people.get()>
                    <Category label="With people" links=PEOPLE />
                </Show>
                <Category label="Settings" links=SETTINGS />
            </nav>
            <Version />
        </div>
    }
}

#[component]
fn Category(label: &'static str, links: &'static [Link]) -> impl IntoView {
    let state = state();
    let current = use_location().pathname;
    let links = links.iter().map(|link| {
        let active = Memo::new(move |_| link.path == Some(current.read().as_str()));
        let content = view! {
            <div
                class="text-on-dark text-normal sider-category-linkcontent"
                class:sider-category-active=active
            >
                <Svg icon=Signal::derive(move || {
                    if active.get() { link.active_icon } else { link.icon }
                }) />
                {link.label}
            </div>
        };
        match link.path {
            Some(path) => view! {
                <a
                    href=path
                    class="sider-category-link"
                    aria-current=move || active.get().then_some("page")
                    on:click=move |_| state.drawer_open.set(false)
                >
                    {content}
                </a>
            }
            .into_any(),
            None => view! {
                <button
                    type="button"
                    class="no-button sider-category-link"
                    on:click=move |_| state.copy_page_link()
                >
                    {content}
                </button>
            }
            .into_any(),
        }
    });
    view! {
        <div class="sider-category-category">
            <div class="text-on-dark text-small sider-category-categoryname">{label}</div>
            {links.collect_view()}
        </div>
    }
}

/// The server looks for updates on GitHub, which can be slow, so this is asked
/// for after the page is there.
#[component]
fn Version() -> impl IntoView {
    let version = crate::ui::fetched(|| (), |()| admin::version());
    view! {
        <div class="sider-versionwrapper">
            {move || {
                version
                    .ok()
                    .map(|info| {
                        view! {
                            <span class="sider-version text-small">"v" {info.version}</span>
                            {info
                                .update_available
                                .then(|| {
                                    view! {
                                        <Hint text="An update is available">
                                            <a
                                                href=RELEASES
                                                target="_blank"
                                                rel="noreferrer"
                                                aria-label="An update is available"
                                            >
                                                <Svg
                                                    icon=Icon::Update
                                                    size=IconSize::Small
                                                    class="sider-update"
                                                />
                                            </a>
                                        </Hint>
                                    }
                                })}
                        }
                    })
            }}
        </div>
    }
}

/// The server cannot know the computer, so Macs correct it after the start.
fn shortcut_name() -> Signal<&'static str> {
    let name = RwSignal::new("ctrl+k");
    Effect::new(move |_| {
        if crate::state::is_mac() {
            name.set("cmd+k");
        }
    });
    name.into()
}

impl State {
    /// Copies the address of this page, with the interval and the token that
    /// lets others see it.
    fn copy_page_link(self) {
        let token = self
            .user
            .read_untracked()
            .as_ref()
            .and_then(|user| user.public_token.clone());
        let Some(token) = token else {
            self.error("No public token generated, go to the settings page to generate one");
            return;
        };
        let link = page_link(
            self.interval.get_untracked().to_query(SHARED_INTERVAL),
            token,
        );
        if link.is_some_and(|link| copy(&link)) {
            self.info("Copied current page to clipboard with public token");
        } else {
            self.error("The browser did not allow to copy the link");
        }
    }
}

fn page_link(interval: Vec<(String, String)>, token: String) -> Option<String> {
    let address = web_sys::Url::new(&window().location().href().ok()?).ok()?;
    let query = address.search_params();
    for (name, value) in interval {
        query.set(&name, &value);
    }
    query.set("token", &token);
    Some(address.href())
}
