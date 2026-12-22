use leptos::prelude::*;
use shared::{catalog::Artist, stats::ItemKind, user::Metric};

use super::{
    Line, Page,
    locales::{DATE_FORMATS, TIMEZONES},
};
use crate::{
    api::catalog,
    components::{BlacklistDialog, Card, ItemLink, Search},
    state::state,
    ui::{Icon, IdealImage, Loaded, Select, Spinner, Svg, fetched},
};

#[component]
pub fn StatisticsSettings() -> impl IntoView {
    let own = !state().is_guest_untracked();
    let cards = vec![
        own.then(|| view! { <HiddenArtists /> }.into_any()),
        own.then(|| view! { <Timezone /> }.into_any()),
        own.then(|| view! { <DateFormat /> }.into_any()),
        own.then(|| view! { <Measurement /> }.into_any()),
    ];
    view! { <Page path="statistics" cards=cards /> }
}

#[component]
fn HiddenArtists() -> impl IntoView {
    let state = state();
    let searching = RwSignal::new(false);
    let asking = RwSignal::new(false);
    let asked = RwSignal::new(None::<(String, String)>);
    let ask = move |id: String, name: String| {
        asked.set(Some((id, name)));
        asking.set(true);
    };
    let ids = Memo::new(move |_| {
        let user = state.user.read();
        let settings = user.as_ref().map(|user| &user.settings);
        settings.map_or_else(Vec::new, |settings| settings.blacklisted_artists.clone())
    });
    let artists = fetched(
        move || ids.get(),
        |ids| async move {
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            catalog::artists(None, ids).await
        },
    );
    let show = move |artists: Vec<Artist>| {
        if artists.is_empty() {
            return view! {
                <span class="text text-normal blacklist-artist-none">
                    "You have not blacklisted any artist"
                </span>
            }
            .into_any();
        }
        let lines = artists.into_iter().map(|artist| {
            let (id, name) = (artist.id.clone(), artist.name.clone());
            view! {
                <div class="blacklist-artist-artist">
                    <IdealImage
                        class="blacklist-artist-artistcover"
                        images=artist.images
                        size=48
                        alt="artist"
                    />
                    <ItemLink kind=ItemKind::Artist id=artist.id name=artist.name.clone() />
                    <button
                        type="button"
                        class="icon-button blacklist-artist-unblacklist"
                        aria-label=format!("Unblacklist {}", artist.name)
                        on:click=move |_| ask(id.clone(), name.clone())
                    >
                        <Svg icon=Icon::Close />
                    </button>
                </div>
            }
        });
        lines.collect_view().into_any()
    };
    let dialog = move || {
        asked.get().map(|(id, name)| {
            view! { <BlacklistDialog open=asking artist_id=id artist_name=name /> }
        })
    };
    view! {
        <Card title="Blacklisted artists">
            <span class="text text-normal blacklist-artist-marginbottom">
                "Blacklist artists so they never appear in the statistics. Blacklisting an artist will remove already existing records and never record them again."
            </span>
            <div class="blacklist-artist">
                <button
                    type="button"
                    class="sider-search-input blacklist-artist-search"
                    on:click=move |_| searching.set(true)
                >
                    "Search..."
                </button>
                <Search
                    open=searching
                    kinds=&[ItemKind::Artist]
                    on_pick=Callback::new(move |(_, id, name)| ask(id, name))
                />
                <Loaded from=artists loading=|| view! { <Spinner /> } children=show />
                {dialog}
            </div>
        </Card>
    }
}

#[component]
fn Timezone() -> impl IntoView {
    let state = state();
    let current = Memo::new(move |_| {
        let user = state.user.read();
        user.as_ref()?.settings.timezone.clone()
    });
    let options = move || {
        let current = current.get();
        // An import can bring one that is not in the list.
        let other = current.filter(|current| !TIMEZONES.contains(&current.as_str()));
        let mut names: Vec<_> = TIMEZONES.iter().map(|name| (*name).to_owned()).collect();
        names.extend(other);
        names.sort();
        let default = (None, "Default timezone".to_owned());
        let names = names.into_iter().map(|name| (Some(name.clone()), name));
        std::iter::once(default).chain(names).collect::<Vec<_>>()
    };
    let choice = view! {
        <Select
            label="Timezone"
            value=current
            options=Signal::derive(options)
            on_change=move |timezone| state.set_timezone(timezone)
        />
    };
    view! {
        <Card title="Timezone">
            <span class="text text-normal setting-explanation">
                "Statistics computed by the server need to know your timezone. Change this if your history does not match computed stats."
            </span>
            <Line left="Timezone" right=choice />
        </Card>
    }
}

#[component]
fn DateFormat() -> impl IntoView {
    let state = state();
    let current = Signal::derive(move || {
        let user = state.user.read();
        let format = user.as_ref().map(|user| user.settings.date_format.clone());
        format.unwrap_or_default()
    });
    let formats = DATE_FORMATS
        .iter()
        .map(|(code, name)| ((*code).to_owned(), (*name).to_owned()));
    let options: Vec<_> = std::iter::once(("default".to_owned(), "Follow browser".to_owned()))
        .chain(formats)
        .collect();
    let choice = view! {
        <Select
            label="Date format"
            value=current
            options=options
            on_change=move |format| state.set_date_format(format)
        />
    };
    view! {
        <Card title="Date format">
            <span class="text text-normal setting-explanation">
                "Format of dates throughout the application for this user."
            </span>
            <Line left="Date format" right=choice />
        </Card>
    }
}

#[component]
fn Measurement() -> impl IntoView {
    let state = state();
    let options = vec![
        (Metric::Number, "Count".to_owned()),
        (Metric::Duration, "Duration".to_owned()),
    ];
    let choice = view! {
        <Select
            label="Stat measurement"
            value=Signal::derive(move || state.metric())
            options=options
            on_change=move |metric| state.set_metric(metric)
        />
    };
    view! {
        <Card title="Stat measurement used">
            <span class="text text-normal setting-explanation">
                "Measurement used to compute most listened elements."
            </span>
            <Line left="Stat measurement" right=choice />
        </Card>
    }
}
