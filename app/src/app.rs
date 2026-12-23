//! Root component and HTML shell.

use leptos::prelude::*;
use leptos_meta::{Body, MetaTags, provide_meta_context};
use leptos_router::{
    components::{Redirect, Route, Router, Routes},
    hooks::{use_location, use_navigate, use_query_map},
    path,
};

use crate::{
    components::{Layout, Message, PlaylistDialog},
    pages::{
        AccountSettings, AdminSettings, Affinity, AffinityAlbums, AffinityArtists, AffinitySongs,
        AlbumStats, AllStats, ArtistStats, Benchmarks, Home, Login, Logout, LongestSessions,
        RegistrationsDisabled, StatisticsSettings, TopAlbums, TopArtists, TopSongs, TrackStats,
        Wrapped,
    },
    state::{SHARED_INTERVAL, Snapshot, State, state},
};

const DESCRIPTION: &str = "Your Spotify is a self-hosted application that tracks what you listen and offers you a \
     dashboard to explore statistics about it!";
const PREVIEW: &str = "/static/your_spotify_1200.png";

pub fn shell(options: LeptosOptions) -> impl IntoView {
    view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8" />
                <meta name="viewport" content="width=device-width, initial-scale=1" />
                <title>"Your Spotify"</title>
                <link rel="icon" href="/favicon.ico" />
                <link rel="apple-touch-icon" href="/logo192.png" />
                <link rel="manifest" href="/manifest.json" />
                <link rel="stylesheet" id="leptos" href=format!("/pkg/{}.css", options.output_name) />
                <meta name="theme-color" content="#000000" />
                <meta name="description" content=DESCRIPTION />
                {open_graph("og:title", "Your Spotify")}
                {open_graph("og:description", DESCRIPTION)}
                {open_graph("og:type", "website")}
                {open_graph("og:image", PREVIEW)}
                <meta name="twitter:card" content="summary_large_image" />
                <meta name="twitter:title" content="Your Spotify" />
                <meta name="twitter:description" content=DESCRIPTION />
                <meta name="twitter:image" content=PREVIEW />
                <AutoReload options=options.clone() />
                <HydrationScripts options />
                <MetaTags />
            </head>
            <body>
                <App />
                <noscript>"You need to enable JavaScript to run this app."</noscript>
            </body>
        </html>
    }
}

fn open_graph(property: &'static str, content: &'static str) -> impl IntoView {
    leptos::html::meta()
        .attr("property", property)
        .attr("content", content)
}

#[component]
pub fn App() -> impl IntoView {
    provide_meta_context();
    let snapshot = SharedValue::new(|| {
        #[cfg(feature = "ssr")]
        let snapshot = Snapshot::of_request();
        // Read from the page instead of calling this
        #[cfg(not(feature = "ssr"))]
        let snapshot = Snapshot::default();
        snapshot
    });
    let state = State::provide(snapshot.into_inner());
    state.update_open_pages();

    view! {
        <Body {..} class=move || state.theme().class() />
        <div class="app">
            <Router>
                <CleanAddress />
                <Message />
                <Layout>
                    <Routes fallback=NotFound>
                        <Route path=path!("/login") view=Login />
                        <Route path=path!("/logout") view=Logout />
                        <Route
                            path=path!("/registrations-disabled")
                            view=RegistrationsDisabled
                        />
                        <Route path=path!("/") view=private(Home) />
                        <Route path=path!("/all") view=private(AllStats) />
                        <Route path=path!("/sessions") view=private(LongestSessions) />
                        <Route path=path!("/wrapped") view=private(Wrapped) />
                        <Route path=path!("/top/songs") view=private(TopSongs) />
                        <Route path=path!("/top/albums") view=private(TopAlbums) />
                        <Route path=path!("/top/artists") view=private(TopArtists) />
                        <Route path=path!("/artist/:id") view=private(ArtistStats) />
                        <Route path=path!("/album/:id") view=private(AlbumStats) />
                        <Route path=path!("/song/:id") view=private(TrackStats) />
                        <Route path=path!("/collaborative/affinity") view=private(Affinity) />
                        <Route
                            path=path!("/collaborative/top/songs/:mode")
                            view=private(AffinitySongs)
                        />
                        <Route
                            path=path!("/collaborative/top/albums/:mode")
                            view=private(AffinityAlbums)
                        />
                        <Route
                            path=path!("/collaborative/top/artists/:mode")
                            view=private(AffinityArtists)
                        />
                        <Route path=path!("/benchmarks") view=private(Benchmarks) />
                        <Route
                            path=path!("/settings")
                            view=|| view! { <Redirect path="/settings/account" /> }
                        />
                        <Route path=path!("/settings/account") view=private(AccountSettings) />
                        <Route path=path!("/settings/statistics") view=private(StatisticsSettings) />
                        <Route path=path!("/settings/admin") view=private(AdminSettings) />
                    </Routes>
                    <PlaylistDialog />
                </Layout>
            </Router>
        </div>
    }
}

/// Pages that need a user, or a public link. Everyone else goes to the login.
fn private<V: IntoView + 'static>(
    page: fn() -> V,
) -> impl Fn() -> AnyView + Clone + Send + Sync + 'static {
    move || {
        let state = state();
        view! {
            <Show
                when=move || state.user.read().is_some()
                fallback=|| view! { <Redirect path="/login" /> }
            >
                {page()}
            </Show>
        }
        .into_any()
    }
}

/// Shared links contain an interval and a token, which the state has read.
/// They leave the address, so that nobody passes them on by accident.
#[component]
fn CleanAddress() -> impl IntoView {
    let query = use_query_map();
    let path = use_location().pathname;
    let navigate = use_navigate();
    Effect::new(move |_| {
        let mut query = query.get_untracked();
        let shared: Vec<String> = ["type", "start", "end", "name"]
            .into_iter()
            .map(|field| format!("{SHARED_INTERVAL}{field}"))
            .chain(["token".to_owned()])
            .filter(|field| query.remove(field).is_some())
            .collect();
        if shared.is_empty() {
            return;
        }
        let address = format!("{}{}", path.get_untracked(), query.to_query_string());
        let options = leptos_router::NavigateOptions {
            replace: true,
            scroll: false,
            ..Default::default()
        };
        navigate(&address, options);
    });
}

#[component]
fn NotFound() -> impl IntoView {
    view! {
        <div class="error">
            <h1 class="text text-title">"Page not found"</h1>
            <a class="text text-normal error-explain" href="/">
                "Go to the start page"
            </a>
        </div>
    }
}
