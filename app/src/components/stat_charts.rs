//! Charts of the chosen interval.

use std::sync::Arc;

use chrono::{Datelike, NaiveDate, NaiveTime};
use leptos::{html, prelude::*};
use shared::{
    catalog::Artist,
    stats::{BestOfHour as Hour, HourCount, Interval, Item, ItemKind, PerPeriod, TimeSplit},
    user::Metric,
};

use super::{card::ChartCard, links::path_to};
use crate::{
    api::{Answer, PublicToken, stats, tops},
    charts::{Chart, Series, Shape, Slot, Tip, TipLine, color, fill, long_name, short_name},
    numbers::{as_float, floor_to, minutes, percent, percent_of},
    state::{ResolvedInterval, state},
    ui::{
        Fetched, Hint, Loaded, Select, Skeleton, best_image, dates::DateWriter, fetched, size_of,
    },
};

const PRIMARY: &str = "var(--primary)";

fn chart_skeleton() -> AnyView {
    view! { <Skeleton width="100%" height="100%" /> }.into_any()
}

/// A line with one number for each period.
#[component]
fn PeriodLine<T, F>(
    title: &'static str,
    class: &'static str,
    fetch: fn(PublicToken, Interval, TimeSplit) -> F,
    value: fn(&T) -> f64,
    /// For averages: periods without plays have none.
    #[prop(optional)]
    skip_empty: bool,
    /// What the axis says
    #[prop(default = |_, value| value.to_string())]
    axis: fn(DateWriter, f64) -> String,
    /// What a point says
    tip: fn(DateWriter, f64) -> String,
) -> impl IntoView
where
    T: Clone + Send + Sync + 'static,
    F: Future<Output = Answer<Vec<PerPeriod<T>>>> + 'static,
{
    let state = state();
    let writer = state.dates();
    let interval = state.resolved_interval();
    let data = fetched(
        move || (state.token(), interval.get()),
        move |(token, resolved): (_, ResolvedInterval)| {
            let ResolvedInterval { interval, split } = resolved;
            let data = fetch(token, interval, split);
            async move { Ok(fill(&data.await?, interval, split, skip_empty)) }
        },
    );
    let show = move |slots: Vec<Slot<T>>| {
        let slots = Arc::new(slots);
        let numbers: Vec<_> = slots
            .iter()
            .map(|slot| slot.value.as_ref().map_or(0.0, value))
            .collect();
        let series = vec![Series {
            color: PRIMARY,
            values: numbers.clone(),
        }];
        let named = slots.clone();
        let x_label = move |index: usize| {
            let slot = named.get(index);
            slot.map_or_else(String::new, |slot| {
                short_name(writer, slot.split, slot.date)
            })
        };
        let point = move |index: usize| {
            let slot = slots.get(index)?;
            let title = long_name(writer, slot.split, slot.date);
            Some(Tip::new(title, tip(writer, *numbers.get(index)?)))
        };
        view! {
            <Chart
                label=title
                shape=Shape::Line
                series=series
                x_label=x_label
                y_label=move |value| axis(writer, value)
                tip=point
            />
        }
    };
    view! {
        <ChartCard title=title class=class>
            <Loaded from=data loading=chart_skeleton children=show />
        </ChartCard>
    }
}

#[component]
pub fn SongsListenedPer(class: &'static str) -> impl IntoView {
    view! {
        <PeriodLine
            title="Songs listened"
            class=class
            fetch=stats::songs_per
            value=|songs| as_float(songs.count)
            tip=|_, value| format!("{value} songs")
        />
    }
}

#[component]
pub fn TimeListenedPer(class: &'static str) -> impl IntoView {
    view! {
        <PeriodLine
            title="Time listened"
            class=class
            fetch=stats::time_per
            value=|time| as_float(time.duration_ms)
            axis=|_, value| format!("{}m", (value / 60_000.0).floor())
            tip=|_, value| format!("{} minutes listened", (value / 60_000.0).floor())
        />
    }
}

#[component]
pub fn DifferentArtistsPer(class: &'static str) -> impl IntoView {
    view! {
        <PeriodLine
            title="Different artists listened"
            class=class
            fetch=stats::different_artists
            value=|artists| as_float(i64::try_from(artists.items.len()).unwrap_or(i64::MAX))
            tip=|_, value| format!("{value} different artists")
        />
    }
}

#[component]
pub fn AverageReleaseDate(class: &'static str) -> impl IntoView {
    view! {
        <PeriodLine
            title="Average album release date"
            class=class
            fetch=stats::release_years
            value=|average| floor_to(average.year, 2)
            skip_empty=true
            axis=write_year
            tip=write_year
        />
    }
}

/// Writes 2015.5 as July 2015.
#[expect(
    clippy::cast_possible_truncation,
    reason = "years and months are small"
)]
fn write_year(writer: DateWriter, year: f64) -> String {
    let month = ((year - year.floor()) * 12.0).floor() as i64;
    NaiveDate::from_yo_opt(year.floor() as i32, 1)
        .and_then(|day| day.with_month(u32::try_from(month).ok()? + 1))
        .map_or_else(String::new, |day| {
            writer.month_name_year(day.and_time(NaiveTime::MIN))
        })
}

#[component]
pub fn AverageArtistsPerSong(class: &'static str) -> impl IntoView {
    view! {
        <PeriodLine
            title="Average feats per song"
            class=class
            fetch=stats::artists_per_song
            value=|featurings| floor_to(featurings.average, 2)
            tip=|_, value| format!("{value} artists")
        />
    }
}

/// When someone listens during the day.
#[component]
pub fn ListeningByHour(class: &'static str) -> impl IntoView {
    const TITLE: &str = "Listening distribution over day";
    let state = state();
    let writer = state.dates();
    let interval = state.resolved_interval();
    let hours = fetched(
        // The metric decides what the server counts.
        move || (state.token(), interval.get().interval, state.metric()),
        |(token, interval, _)| stats::by_hour(token, interval),
    );
    let show = move |hours: Vec<HourCount>| {
        let counts = per_hour(&hours, |hour| (hour.hour, hour.count));
        let total: i64 = counts.iter().sum();
        let shares: Vec<_> = counts
            .iter()
            .map(|count| percent_of(*count, total, 1))
            .collect();
        let series = vec![Series {
            color: PRIMARY,
            values: shares.clone(),
        }];
        let by_songs = state.metric() == Metric::Number;
        let tip = move |index: usize| {
            let (share, count) = (shares.get(index)?, *counts.get(index)?);
            let part = if by_songs {
                format!("{count} out of {total} songs")
            } else {
                format!("{} out of {} minutes", minutes(count), minutes(total))
            };
            Some(Tip::new(
                hour_name(writer, index),
                format!("{share}% of your daily listening\n{part}"),
            ))
        };
        view! {
            <Chart
                label=TITLE
                shape=Shape::Bars
                series=series
                x_label=move |index| hour_name(writer, index)
                y_label=|value: f64| format!("{value}%")
                tip=tip
            />
        }
    };
    view! {
        <ChartCard title=TITLE class=class>
            <Loaded from=hours loading=chart_skeleton children=show />
        </ChartCard>
    }
}

/// 24 numbers, zero for hours that are missing.
pub fn per_hour<T>(hours: &[T], read: impl Fn(&T) -> (i32, i64)) -> Vec<i64> {
    let find = |wanted| {
        let mut hours = hours.iter().map(&read);
        hours
            .find(|(hour, _)| *hour == wanted)
            .map_or(0, |(_, count)| count)
    };
    (0..24).map(find).collect()
}

fn hour_name(writer: DateWriter, index: usize) -> String {
    writer.hour_of_day(i32::try_from(index).unwrap_or_default())
}

/// Width of a bar with its picture
const ROOM_PER_ARTIST: f64 = 50.0;
/// Left and right of the chart, inside its card
const CARD_PADDING: f64 = 32.0;
const PICTURE_SIZE: i32 = 32;

#[component]
pub fn BestArtists(class: &'static str) -> impl IntoView {
    const TITLE: &str = "Best artists";
    let state = state();
    let interval = state.resolved_interval();
    let node = NodeRef::<html::Div>::new();
    let size = size_of(node);
    let shown = Memo::new(move |_| {
        let (width, _) = size.get();
        (0..20)
            .take_while(|index| (f64::from(*index) + 1.0) * ROOM_PER_ARTIST <= width + CARD_PADDING)
            .count()
    });
    let artists = fetched(
        move || (state.token(), interval.get().interval),
        |(token, interval)| tops::top(token, interval, ItemKind::Artist, 0, 20),
    );
    let show = move |top: Vec<shared::stats::TopItem>| {
        let top = Arc::new(top);
        move || {
            let top = top.clone();
            let counts = top.iter().take(shown.get());
            let series = vec![Series {
                color: PRIMARY,
                values: counts.map(|item| as_float(item.count)).collect(),
            }];
            let pictured = top.clone();
            let picture = move |index: usize| match pictured.get(index) {
                Some(item) => view! { <ArtistPicture artist=item.artist.clone() /> }.into_any(),
                None => ().into_any(),
            };
            let tip = move |index: usize| {
                let item = top.get(index)?;
                Some(Tip::new(
                    format!("Rank {}", index + 1),
                    format!("You listened to {} {} times", item.artist.name, item.count),
                ))
            };
            view! {
                <Chart
                    label=TITLE
                    shape=Shape::Bars
                    series=series
                    x_label=|_| String::new()
                    y_label=|value: f64| value.to_string()
                    tip=tip
                    picture=picture
                />
            }
        }
    };
    view! {
        <ChartCard title=TITLE class=class>
            <div class="chart-size" node_ref=node>
                <Loaded from=artists loading=chart_skeleton children=show />
            </div>
        </ChartCard>
    }
}

/// Below the bar of the artist
#[component]
fn ArtistPicture(artist: Artist) -> impl IntoView {
    let image = best_image(&artist.images, PICTURE_SIZE);
    view! {
        <foreignObject x=-PICTURE_SIZE / 2 y="0" width=PICTURE_SIZE height=PICTURE_SIZE>
            <Hint text=artist.name.clone()>
                <a href=path_to(ItemKind::Artist, &artist.id) aria-label=artist.name.clone()>
                    <img
                        class="chart-picture"
                        src=image
                        alt=""
                        width=PICTURE_SIZE
                        height=PICTURE_SIZE
                    />
                </a>
            </Hint>
        </foreignObject>
    }
}

/// How the plays of each period are shared between artists.
#[component]
pub fn ArtistDistribution(class: &'static str) -> impl IntoView {
    const TITLE: &str = "Artist listening distribution";
    let state = state();
    let writer = state.dates();
    let interval = state.resolved_interval();
    let periods = fetched(
        move || (state.token(), interval.get()),
        |(token, resolved): (_, ResolvedInterval)| async move {
            let ResolvedInterval { interval, split } = resolved;
            let periods = stats::most_listened_artists(token, interval, split).await?;
            Ok(fill(&periods, interval, split, false))
        },
    );
    let show = move |slots: Vec<Slot<shared::stats::Ranking<Artist>>>| {
        // In the order in which they first appear
        let mut artists: Vec<Artist> = Vec::new();
        for counted in slots.iter().filter_map(|slot| slot.value.as_ref()) {
            for artist in counted.items.iter().map(|counted| &counted.item) {
                if !artists.iter().any(|known| known.id == artist.id) {
                    artists.push(artist.clone());
                }
            }
        }
        let shares = |artist: &Artist| {
            let share = |slot: &Slot<shared::stats::Ranking<Artist>>| {
                let items = slot.value.as_ref().map_or(&[][..], |value| &value.items);
                let total: i64 = items.iter().map(|counted| counted.count).sum();
                let own = items.iter().find(|counted| counted.item.id == artist.id);
                own.map_or(0.0, |own| as_float(own.count) / as_float(total))
            };
            slots.iter().map(share).collect()
        };
        let series: Vec<_> = artists
            .iter()
            .enumerate()
            .map(|(index, artist)| Series {
                color: color(index),
                values: shares(artist),
            })
            .collect();
        let names: Arc<Vec<_>> = Arc::new(artists.into_iter().map(|artist| artist.name).collect());
        let dates: Arc<Vec<_>> =
            Arc::new(slots.iter().map(|slot| (slot.split, slot.date)).collect());
        let values = series.clone();
        let named = dates.clone();
        let tip = move |index: usize| {
            let (split, date) = *dates.get(index)?;
            let mut lines: Vec<_> = values
                .iter()
                .zip(names.iter())
                .filter_map(|(series, name)| {
                    let share = *series.values.get(index)?;
                    (share > 0.0).then_some((share, series.color, name))
                })
                .collect();
            lines.sort_by(|a, b| b.0.total_cmp(&a.0));
            let lines = lines.into_iter().map(|(share, color, name)| TipLine {
                color: Some(color),
                text: format!("{name}: {}%", percent(share, 1.0, 1)),
            });
            Some(Tip {
                title: long_name(writer, split, date),
                lines: lines.collect(),
            })
        };
        let x_label = move |index: usize| {
            let period = named.get(index);
            period.map_or_else(String::new, |(split, date)| {
                short_name(writer, *split, *date)
            })
        };
        view! {
            <Chart
                label=TITLE
                shape=Shape::Areas
                series=series
                x_label=x_label
                y_label=|value: f64| format!("{}%", (value * 100.0).floor())
                tip=tip
            />
        }
    };
    view! {
        <ChartCard title=TITLE class=class>
            <Loaded from=periods loading=chart_skeleton children=show />
        </ChartCard>
    }
}

/// The favorites of each hour of the day.
#[component]
pub fn BestOfHour(class: &'static str) -> impl IntoView {
    let state = state();
    let writer = state.dates();
    let interval = state.resolved_interval();
    let kind = RwSignal::new(ItemKind::Artist);
    let hours: Fetched<(ItemKind, Vec<Hour>)> = fetched(
        move || (state.token(), interval.get().interval, kind.get()),
        |(token, interval, kind)| async move {
            Ok((kind, tops::best_by_hour(token, interval, kind).await?))
        },
    );
    let show = move |(kind, hours): (ItemKind, Vec<Hour>)| {
        let hours = Arc::new(hours);
        let mut ids: Vec<&str> = Vec::new();
        for id in hours
            .iter()
            .flat_map(|hour| &hour.items)
            .map(|item| id_of(&item.item))
        {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let share = |hour: usize, id: &str| {
            let hour = hours
                .iter()
                .find(|found| usize::try_from(found.hour) == Ok(hour))?;
            let item = hour.items.iter().find(|item| id_of(&item.item) == id)?;
            Some((
                percent_of(item.count, hour.total, 1),
                name_of(&item.item).to_owned(),
            ))
        };
        let series: Vec<_> = ids
            .iter()
            .enumerate()
            .map(|(index, id)| Series {
                color: color(index),
                values: (0..24)
                    .map(|hour| share(hour, id).map_or(0.0, |(share, _)| share))
                    .collect(),
            })
            .collect();
        let lines: Vec<Vec<TipLine>> = (0..24)
            .map(|hour| {
                let lines = ids.iter().enumerate().filter_map(|(index, id)| {
                    let (share, name) = share(hour, id)?;
                    Some(TipLine {
                        color: Some(color(index)),
                        text: format!("{share}% of {name}"),
                    })
                });
                lines.collect()
            })
            .collect();
        let tip = move |index: usize| {
            let lines = lines.get(index)?.clone();
            let kind = plural(kind);
            let hour = hour_name(writer, index);
            Some(Tip {
                title: format!("20 most listened {kind} at {hour}"),
                lines,
            })
        };
        view! {
            <Chart
                label="Best of each hour of the day"
                shape=Shape::Bars
                series=series
                x_label=move |index| hour_name(writer, index)
                y_label=|value: f64| value.to_string()
                tip=tip
            />
        }
    };
    let options: Vec<_> = [ItemKind::Artist, ItemKind::Album, ItemKind::Track]
        .map(|kind| (kind, plural(kind).to_owned()))
        .to_vec();
    let choice = view! {
        <div class="chart-choice">
            <Select label="Best of each hour" value=kind options=options on_change=move |chosen| kind.set(chosen) />
        </div>
    };
    view! {
        <ChartCard
            title=Signal::derive(move || format!("Best {} for hour of day", plural(kind.get())))
            right=choice.into_any()
            class=class
        >
            <Loaded from=hours loading=chart_skeleton children=show />
        </ChartCard>
    }
}

fn plural(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Artist => "artists",
        ItemKind::Album => "albums",
        ItemKind::Track => "tracks",
    }
}

fn id_of(item: &Item) -> &str {
    match item {
        Item::Track(track) => &track.id,
        Item::Album(album) => &album.id,
        Item::Artist(artist) => &artist.id,
    }
}

fn name_of(item: &Item) -> &str {
    match item {
        Item::Track(track) => &track.name,
        Item::Album(album) => &album.name,
        Item::Artist(artist) => &artist.name,
    }
}
