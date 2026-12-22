//! What several users like in common.

use leptos::prelude::*;
use leptos_router::hooks::{use_navigate, use_params_map, use_query_map};
use shared::{
    catalog::Image,
    stats::{Affinity as Shared, AffinityMode, Interval, ItemKind, UserShare},
};
use uuid::Uuid;

use crate::{
    api::affinity,
    components::{
        CreatePlaylistButton, DEFAULT_COUNT, Header, IntervalSelector, ItemLink, PlayButton,
        TrackMenu,
    },
    state::{IntervalChoice, PlaylistDraft, State, state},
    ui::{
        Checkbox, Hint, Icon, IconSize, IdealImage, Loaded, Select, Spinner, Svg, dates, fetched,
    },
};

/// Fields of the interval start with this, not to be mixed up with the one of
/// all other pages.
const PREFIX: &str = "c";

#[component]
pub fn Affinity() -> impl IntoView {
    let state = state();
    let chosen = RwSignal::new(Vec::<Uuid>::new());
    let mode = RwSignal::new(AffinityMode::Minima);
    let kind = RwSignal::new(ItemKind::Track);
    let interval = RwSignal::new(IntervalChoice::ThisWeek);

    let navigate = use_navigate();
    let compute = move |_| {
        let ids: Vec<_> = chosen
            .read_untracked()
            .iter()
            .map(Uuid::to_string)
            .collect();
        let mut query = leptos_router::params::ParamsMap::new();
        query.insert("ids", ids.join(","));
        for (name, value) in interval.get_untracked().to_query(PREFIX) {
            query.insert(name, value);
        }
        let path = format!(
            "/collaborative/top/{}/{}{}",
            plural(kind.get_untracked()),
            mode.get_untracked(),
            query.to_query_string(),
        );
        navigate(&path, Default::default());
    };

    let own_id = move || state.user.read().as_ref().map(|user| user.id);
    let accounts = move || {
        let accounts = state.accounts.get().into_iter().map(|account| {
            let id = account.id;
            let is_own = own_id() == Some(id);
            let checked = Memo::new(move |_| is_own || chosen.read().contains(&id));
            let toggle = move |checked: bool| {
                chosen.update(|chosen| {
                    chosen.retain(|other| *other != id);
                    if checked {
                        chosen.push(id);
                    }
                });
            };
            view! {
                <label class="affinity-account">
                    <span class="text text-normal">{account.username}</span>
                    <Checkbox checked=checked on_change=toggle disabled=is_own />
                </label>
            }
        });
        accounts.collect_view()
    };
    let modes = vec![
        (AffinityMode::Minima, "Minima".to_owned()),
        (AffinityMode::Average, "Average".to_owned()),
    ];
    let kinds = vec![
        (ItemKind::Track, "Songs".to_owned()),
        (ItemKind::Album, "Albums".to_owned()),
        (ItemKind::Artist, "Artists".to_owned()),
    ];
    view! {
        <div class="affinity">
            <Header
                hide_interval=true
                title=view! {
                    <div class="affinity-title">
                        "Affinity "
                        <Hint content=|| view! { <Explanation /> }>
                            <span class="i-tooltip-icon hint-anchor" tabindex="0" aria-label="How it works">
                                <Svg icon=Icon::Info size=IconSize::Small />
                            </span>
                        </Hint>
                    </div>
                }
                subtitle="Compute the affinity you have with somebody using YourSpotify"
            />
            <div class="affinity-content">
                <div>
                    <div class="affinity-accountselection">
                        <h2 class="text text-big affinity-section">"Users"</h2>
                        {accounts}
                    </div>
                    <div class="affinity-modeselection">
                        <h2 class="text text-big affinity-section">"Mode"</h2>
                        <Select
                            label="Mode"
                            value=mode
                            options=modes
                            on_change=move |chosen| mode.set(chosen)
                        />
                    </div>
                    <div class="affinity-typeselection">
                        <h2 class="text text-big affinity-section">"Type"</h2>
                        <Select
                            label="Type"
                            value=kind
                            options=kinds
                            on_change=move |chosen| kind.set(chosen)
                        />
                    </div>
                    <div class="affinity-timeselection">
                        <h2 class="text text-big affinity-section">"Interval"</h2>
                        <IntervalSelector tiny=true value=interval on_change=interval />
                    </div>
                    <button
                        type="button"
                        class="button button-contained"
                        disabled=move || chosen.read().is_empty()
                        on:click=compute
                    >
                        "Calculate affinity"
                    </button>
                </div>
            </div>
        </div>
    }
}

fn plural(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Track => "songs",
        ItemKind::Album => "albums",
        ItemKind::Artist => "artists",
    }
}

/// What the address of a result asks for.
#[derive(Debug, Clone, PartialEq)]
struct Request {
    /// With the user who asks, first
    user_ids: Vec<Uuid>,
    interval: Interval,
    mode: AffinityMode,
}

impl Request {
    fn draft(&self) -> PlaylistDraft {
        PlaylistDraft::Affinity {
            interval: self.interval,
            count: DEFAULT_COUNT,
            user_ids: self.user_ids.clone(),
            mode: self.mode,
        }
    }
}

fn request_in_address(state: State) -> Memo<Request> {
    let (params, query) = (use_params_map(), use_query_map());
    let now = StoredValue::new(dates::now());
    Memo::new(move |_| {
        let query = query.read();
        let ids = query.get("ids").unwrap_or_default();
        let own_id = state.user.read().as_ref().map(|user| user.id);
        let mut user_ids: Vec<_> = own_id.into_iter().collect();
        for id in ids.split(',').filter_map(|id| id.parse().ok()) {
            if !user_ids.contains(&id) {
                user_ids.push(id);
            }
        }
        // "All" starts when the first of them listened to something.
        let accounts = state.accounts.read();
        let first = accounts
            .iter()
            .filter(|account| user_ids.contains(&account.id))
            .filter_map(|account| account.first_listened_at)
            .min();
        let choice = IntervalChoice::from_query(PREFIX, |name| query.get(name));
        let mode = params.read().get("mode");
        Request {
            user_ids,
            interval: choice.resolve(now.get_value(), first).interval,
            mode: mode
                .and_then(|mode| mode.parse().ok())
                .unwrap_or(AffinityMode::Minima),
        }
    })
}

/// One line of a result
#[derive(Clone)]
struct Row {
    id: String,
    name: String,
    images: Vec<Image>,
    /// Of a track or album
    artist: Option<shared::catalog::Artist>,
    track: Option<shared::catalog::Track>,
    enjoyed_most_by: Option<Uuid>,
}

fn fan(users: &[UserShare]) -> Option<Uuid> {
    let most = users.iter().max_by(|a, b| a.share.total_cmp(&b.share))?;
    // If several enjoy it the same, the first one
    let first = users.iter().find(|user| user.share >= most.share)?;
    Some(first.user_id)
}

#[component]
pub fn AffinitySongs() -> impl IntoView {
    view! { <Results kind=ItemKind::Track /> }
}

#[component]
pub fn AffinityAlbums() -> impl IntoView {
    view! { <Results kind=ItemKind::Album /> }
}

#[component]
pub fn AffinityArtists() -> impl IntoView {
    view! { <Results kind=ItemKind::Artist /> }
}

#[component]
fn Results(kind: ItemKind) -> impl IntoView {
    let state = state();
    let request = request_in_address(state);
    let rows = fetched(
        move || request.get(),
        move |request| async move {
            let shown = request.clone();
            let Request {
                user_ids,
                interval,
                mode,
            } = request;
            let rows: Vec<Row> = match kind {
                ItemKind::Track => {
                    let found = affinity::affinity_tracks(user_ids, interval, mode).await?;
                    let row = |Shared { item, users, .. }: Shared<_>| {
                        let shared::stats::AffinityTrack {
                            track,
                            album,
                            artist,
                        } = item;
                        Row {
                            id: track.id.clone(),
                            name: track.name.clone(),
                            images: album.images,
                            artist: Some(artist),
                            track: Some(track),
                            enjoyed_most_by: fan(&users),
                        }
                    };
                    found.into_iter().map(row).collect()
                }
                ItemKind::Album => {
                    let found = affinity::affinity_albums(user_ids, interval, mode).await?;
                    let row = |Shared { item, users, .. }: Shared<_>| {
                        let shared::stats::AffinityAlbum { album, artist } = item;
                        Row {
                            id: album.id,
                            name: album.name,
                            images: album.images,
                            artist: Some(artist),
                            track: None,
                            enjoyed_most_by: fan(&users),
                        }
                    };
                    found.into_iter().map(row).collect()
                }
                ItemKind::Artist => {
                    let found = affinity::affinity_artists(user_ids, interval, mode).await?;
                    let row = |Shared { item, users, .. }: Shared<shared::catalog::Artist>| Row {
                        id: item.id,
                        name: item.name,
                        images: item.images,
                        artist: None,
                        track: None,
                        enjoyed_most_by: fan(&users),
                    };
                    found.into_iter().map(row).collect()
                }
            };
            Ok((shown, rows))
        },
    );
    let name_of = move |id: Uuid| {
        let accounts = state.accounts.read_untracked();
        let account = accounts.iter().find(|account| account.id == id);
        account.map(|account| account.username.clone())
    };
    let title = match kind {
        ItemKind::Track => "Affinity by song",
        ItemKind::Album => "Affinity by album",
        ItemKind::Artist => "Affinity by artist",
    };
    let show = move |(request, rows): (Request, Vec<Row>)| {
        let names: Vec<_> = request
            .user_ids
            .iter()
            .copied()
            .filter_map(name_of)
            .collect();
        let Interval { start, end } = request.interval;
        let subtitle = format!(
            "Affinity computed between {} in {} mode, from {}",
            names.join(", "),
            request.mode,
            state.dates().interval(start, end),
        );
        let create = (kind == ItemKind::Track).then(|| {
            view! {
                <div class="affinity-list-addtoplaylist">
                    <CreatePlaylistButton draft=move |()| request.draft() />
                </div>
            }
        });
        let rows = rows.into_iter().enumerate().map(|(index, row)| {
            let fan = row.enjoyed_most_by.and_then(name_of);
            view! { <ResultRow kind=kind index=index row=row fan=fan /> }
        });
        view! {
            <Header title=title subtitle=subtitle hide_interval=true />
            <div class="affinity-list-content">{create} {rows.collect_view()}</div>
        }
    };
    let loading = || {
        view! {
            <div class="affinity-list-loading">
                <Spinner size=18 />
                <div class="text text-normal">"Loading your data"</div>
            </div>
        }
    };
    view! { <Loaded from=rows loading=loading children=show /> }
}

#[component]
fn ResultRow(kind: ItemKind, index: usize, row: Row, fan: Option<String>) -> impl IntoView {
    let cover = if kind == ItemKind::Track {
        view! {
            <PlayButton track_id=row.id.clone() covers=row.images class="affinity-list-image" />
        }
        .into_any()
    } else {
        view! { <IdealImage images=row.images size=48 class="row-cover affinity-list-image" /> }
            .into_any()
    };
    let artist = row.artist.map(|artist| {
        view! {
            <ItemLink
                kind=ItemKind::Artist
                id=artist.id
                name=artist.name

            />
        }
    });
    view! {
        <div class="play-button-holder affinity-list-row">
            <strong class="text text-normal affinity-list-ranking">"#" {index + 1}</strong>
            {cover}
            <div class="affinity-list-name">
                <div>
                    <ItemLink kind=kind id=row.id name=row.name />
                </div>
                {artist}
            </div>
            <div class="affinity-list-enjoyed">
                <span class="text text-normal">"Most enjoyed by " <strong>{fan}</strong></span>
            </div>
            {row.track.map(|track| view! { <TrackMenu track=track /> })}
        </div>
    }
}

#[component]
fn Explanation() -> impl IntoView {
    view! {
        <p>
            "The affinity represents the probability the user like the same songs. The affinity feature comes with two "
            <strong>"modes"</strong>":"
        </p>
        <ul>
            <li>
                <strong>"Average"</strong>
                ": bases the ranking on the average of the proportion each people listening to a specific element. If A listens to a song 50% of his time, B 25% and C 0%, the average will be 25%, thus ranking higher than A 12%, B 12% and C 12%."
            </li>
            <li>
                <strong>"Minima"</strong>
                ": bases the ranking on the minimal proportion of each people listening to a specific element. If A listens to a song 50% of his time, B 25% and C 0%, the minima will be 0%, thus ranking lower than A 100% B 5% and C 1%."
            </li>
        </ul>
        <p>
            "Average can mean that the top songs will satisfy a lot some people while minima means that the top songs will be known by everyone but not enjoyed as much for everyone."
        </p>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_of_equal_fans_wins() {
        let share = |id, share| UserShare {
            user_id: Uuid::from_u128(id),
            count: 1,
            share,
        };
        let users = [share(1, 0.1), share(2, 0.3), share(3, 0.3)];
        assert_eq!(fan(&users), Some(Uuid::from_u128(2)));
        assert_eq!(fan(&[]), None);
    }
}
