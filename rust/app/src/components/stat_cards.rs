//! Single numbers and favorites of the chosen interval.

use leptos::prelude::*;
use shared::{
    catalog::Image,
    stats::{Interval, ItemKind, PerPeriod, TimeSplit, TopItem},
};

use super::{card::Card, links::ItemLink};
use crate::{
    api::{Answer, PublicToken, stats, tops},
    numbers::{minutes, percent_more},
    state::{ResolvedInterval, state},
    ui::{Fetched, Loaded, Skeleton, TextSkeleton, fetched, first_image},
};

#[component]
pub fn SongsListened() -> impl IntoView {
    view! {
        <Comparison
            title="Songs listened"
            fetch=stats::songs_per
            count=|songs| songs.count
            show=|songs| {
                let songs = songs.unwrap_or_default();
                view! {
                    <div class="comparison-twonumbers">
                        <span class="text text-huge">{songs.count}</span>
                        <span class="text text-small">{songs.differents} " diff."</span>
                    </div>
                }
                    .into_any()
            }
        />
    }
}

#[component]
pub fn TimeListened() -> impl IntoView {
    view! {
        <Comparison
            title="Time listened"
            fetch=stats::time_per
            count=|time| time.duration_ms
            show=|time| {
                let minutes = minutes(time.unwrap_or_default().duration_ms);
                view! { <span class="text text-huge">{minutes} " minutes"</span> }.into_any()
            }
        />
    }
}

#[component]
pub fn ArtistsListened() -> impl IntoView {
    view! {
        <Comparison
            title="Artists listened"
            fetch=stats::different_artists
            count=|artists| as_count(artists.items.len())
            show=|artists| {
                let count = artists.map_or(0, |artists| artists.items.len());
                view! { <span class="text text-huge">{count} " different"</span> }.into_any()
            }
        />
    }
}

fn as_count(length: usize) -> i64 {
    i64::try_from(length).unwrap_or(i64::MAX)
}

/// A number, and how it changed since the interval before this one.
#[component]
fn Comparison<T, F>(
    title: &'static str,
    fetch: fn(PublicToken, Interval, TimeSplit) -> F,
    count: fn(&T) -> i64,
    show: fn(Option<T>) -> AnyView,
) -> impl IntoView
where
    T: Clone + Send + Sync + 'static,
    F: Future<Output = Answer<Vec<PerPeriod<T>>>> + 'static,
{
    let state = state();
    let interval = state.resolved_interval();
    let values = fetched(
        move || (state.token(), interval.get()),
        move |(token, resolved): (_, ResolvedInterval)| {
            let now = fetch(token.clone(), resolved.interval, TimeSplit::All);
            let before = fetch(token, resolved.previous(), TimeSplit::All);
            async move {
                let (now, before) = futures_util::future::try_join(now, before).await?;
                let first = |values: Vec<PerPeriod<T>>| values.into_iter().next();
                Ok((
                    first(now).map(|now| now.value),
                    first(before).map(|before| before.value),
                ))
            }
        },
    );
    let loading = || {
        view! {
            <div class="comparison">
                <span class="text text-normal">
                    <TextSkeleton width="50px" />
                </span>
                <span class="text text-normal">
                    <TextSkeleton width="200px" />
                </span>
            </div>
        }
    };
    view! {
        <Card title=title>
            <Loaded from=values loading=loading let((now, before))>
                {
                    let number = |value: &Option<T>| value.as_ref().map_or(0, count);
                    let change = percent_more(number(&before), number(&now));
                    let (class, word) = if change < 0 {
                        ("text text-normal comparison-less", "less")
                    } else {
                        ("text text-normal comparison-more", "more")
                    };
                    let unit = state.interval.get_untracked().unit();
                    view! {
                        <div class="comparison fade">
                            {show(now)} <span class="text text-normal">
                                <strong class=class>{change.unsigned_abs()} "%"</strong>
                                {format!("\u{a0}{word} than last {unit}")}
                            </span>
                        </div>
                    }
                }
            </Loaded>
        </Card>
    }
}

#[component]
pub fn BestArtist() -> impl IntoView {
    let best = fetch_best(ItemKind::Artist);
    let details = |best: TopItem| {
        let numbers = view! {
            <Number value=best.count label="songs listened" />
            <Number value=minutes(best.duration_ms) label="minutes listened" />
            <Number value=best.differents label="different songs" />
        };
        Details {
            image: first_image(&best.artist.images),
            alt: "Your best artist",
            kind: ItemKind::Artist,
            id: best.artist.id,
            name: best.artist.name,
            numbers: numbers.into_any(),
        }
    };
    view! { <Favorite title="Best artist" from=best details=details /> }
}

#[component]
pub fn BestSong() -> impl IntoView {
    let best = fetch_best(ItemKind::Track);
    let details = |best: TopItem| {
        let numbers = view! {
            <Number value=best.count label="times listened" />
            <Number value=minutes(best.duration_ms) label="minutes listened" />
        };
        Details {
            image: first_image(&best.album.images),
            alt: "Your best song",
            kind: ItemKind::Track,
            id: best.track.id,
            name: best.track.name,
            numbers: numbers.into_any(),
        }
    };
    view! { <Favorite title="Best song" from=best details=details /> }
}

fn fetch_best(kind: ItemKind) -> Fetched<Option<TopItem>> {
    let state = state();
    let interval = state.resolved_interval();
    fetched(
        move || (state.token(), interval.get().interval),
        move |(token, interval)| async move {
            let top = tops::top(token, interval, kind, 0, 1).await?;
            Ok(top.into_iter().next())
        },
    )
}

struct Details {
    image: String,
    alt: &'static str,
    kind: ItemKind,
    id: String,
    name: String,
    numbers: AnyView,
}

#[component]
fn Favorite(
    title: &'static str,
    from: Fetched<Option<TopItem>>,
    details: fn(TopItem) -> Details,
) -> impl IntoView {
    let loading = || {
        view! {
            <div class="favorite-container">
                <div class="favorite-imgcontainer">
                    <Skeleton class="favorite-image favorite-skeleton" height="100%" />
                </div>
                <div class="favorite-stats">
                    <TextSkeleton width="40%" />
                    <div class="favorite-statnumbers">
                        <div class="text text-big">
                            <TextSkeleton width="60%" />
                        </div>
                        <div class="text text-big">
                            <TextSkeleton width="50%" />
                        </div>
                    </div>
                </div>
            </div>
        }
    };
    let show = move |best: Option<TopItem>| {
        let (image, alt, name, numbers) = match best.map(details) {
            Some(details) => {
                let name = view! {
                    <strong>
                        <ItemLink
                            kind=details.kind
                            id=details.id
                            name=details.name
                            class="text text-huge"
                        />
                    </strong>
                };
                (
                    details.image,
                    details.alt,
                    name.into_any(),
                    Some(details.numbers),
                )
            }
            None => {
                let name = view! { <strong class="text text-big">"No data"</strong> };
                (first_image(&[] as &[Image]), "", name.into_any(), None)
            }
        };
        view! {
            <div class="favorite-container fade">
                <div class="favorite-imgcontainer">
                    <img class="favorite-image" src=image alt=alt />
                </div>
                <div class="favorite-stats">
                    {name} <div class="favorite-statnumbers">{numbers}</div>
                </div>
            </div>
        }
    };
    view! {
        <Card title=title class="favorite">
            <Loaded from=from loading=loading children=show />
        </Card>
    }
}

#[component]
fn Number(value: i64, label: &'static str) -> impl IntoView {
    view! {
        <span class="text text-big">
            <strong>{value}</strong>
            " "
            {label}
        </span>
    }
}
