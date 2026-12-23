//! Wrapped: the year from January to November, told one slide at a time.

use chrono::{NaiveDate, NaiveTime};
use leptos::prelude::*;
use shared::{
    catalog::Image,
    stats::{ItemKind, TopItem},
    wrapped::{FIRST_LATE_MONTH, MonthSong, Tops, Wrapped as Year, YearTops},
};

use crate::{
    api::wrapped::{load_wrapped, load_year_tops},
    components::{Header, ItemLink},
    numbers::{as_float, grouped, minutes},
    state::state,
    ui::{
        Icon, IdealImage, Loaded, SpinnerBlock, Svg,
        dates::{DateWriter, hours_and_minutes, to_local},
        fetched, fetched_unless,
    },
};

const COVER: i32 = 56;
const LARGE_COVER: i32 = 220;
const MS_PER_DAY: f64 = 86_400_000.0;

#[component]
pub fn Wrapped() -> impl IntoView {
    let state = state();
    let year = fetched(move || state.token(), load_wrapped);
    let loading = || view! { <SpinnerBlock text="Wrapping up your year" /> };
    let show = |year: Option<Year>| match year {
        None => view! {
            <p class="wrapped-note text text-normal">
                "Wrapped is here in December and January. Come back then!"
            </p>
        }
        .into_any(),
        Some(year) if year.songs.count == 0 => view! {
            <p class="wrapped-note text text-normal">
                {format!("There are no songs between January and November {}.", year.year)}
            </p>
        }
        .into_any(),
        Some(year) => view! { <Story year=year /> }.into_any(),
    };
    view! {
        <Header
            title="Wrapped"
            subtitle="Your year in music, from January to November"
            hide_interval=true
        />
        <div class="wrapped-content">
            <Loaded from=year loading=loading children=show />
        </div>
    }
}

#[component]
fn Story(year: Year) -> impl IntoView {
    let state = state();
    let slides = slides(&year, state.dates());
    let count = slides.len();
    let current = RwSignal::new(0_usize);
    let back = move || current.update(|slide| *slide = slide.saturating_sub(1));
    let forward = move || current.update(|slide| *slide = (*slide + 1).min(count - 1));

    Effect::new(move |_| {
        let listener = window_event_listener(leptos::ev::keydown, move |event| {
            let elsewhere = state.search_open.get_untracked()
                || state.drawer_open.get_untracked()
                || event.ctrl_key()
                || event.alt_key()
                || event.meta_key()
                || event.shift_key();
            match event.key().as_str() {
                _ if elsewhere => {}
                "ArrowLeft" => back(),
                "ArrowRight" => forward(),
                _ => {}
            }
        });
        on_cleanup(move || listener.remove());
    });

    let steps = (0..count)
        .map(|slide| {
            view! {
                <button
                    type="button"
                    class="no-button wrapped-step"
                    class:wrapped-step-done=move || slide <= current.get()
                    aria-label=format!("Slide {} of {count}", slide + 1)
                    aria-current=move || (slide == current.get()).then_some("step")
                    on:click=move |_| current.set(slide)
                ></button>
            }
        })
        .collect_view();
    let slides = slides
        .into_iter()
        .enumerate()
        .map(|(slide, content)| {
            view! {
                <div class="wrapped-slide" hidden=move || slide != current.get()>
                    {content}
                </div>
            }
        })
        .collect_view();
    view! {
        <section
            class=move || format!("wrapped-story wrapped-color-{}", current.get() % 5)
            aria-label=format!("Wrapped {}", year.year)
        >
            <div class="wrapped-steps">{steps}</div>
            <div class="wrapped-slides" aria-live="polite">
                {slides}
            </div>
            <div class="wrapped-buttons">
                <button
                    type="button"
                    class="no-button wrapped-button"
                    aria-label="Previous slide"
                    disabled=move || current.get() == 0
                    on:click=move |_| back()
                >
                    <Svg icon=Icon::Left />
                </button>
                <button
                    type="button"
                    class="no-button wrapped-button"
                    aria-label="Next slide"
                    disabled=move || current.get() + 1 == count
                    on:click=move |_| forward()
                >
                    <Svg icon=Icon::Right />
                </button>
            </div>
        </section>
    }
}

/// Leaves out slides that would be empty.
fn slides(year: &Year, dates: DateWriter) -> Vec<AnyView> {
    [
        Some(welcome(year)),
        Some(time(year)),
        Some(songs(year)),
        Some(artists(year)),
        ranking("Your top artists", ItemKind::Artist, &year.top_artists),
        ranking("Your top songs", ItemKind::Track, &year.top_tracks),
        ranking("Your top albums", ItemKind::Album, &year.top_albums),
        genres(year),
        months(year, dates),
        month_songs(year, dates),
        late_tops(year, dates),
        Some(habits(year, dates)),
        history(year),
        Some(summary(year)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn welcome(year: &Year) -> AnyView {
    view! {
        <p class="wrapped-lead">"Your year in music"</p>
        <h2 class="wrapped-huge">{year.year} " Wrapped"</h2>
        <p class="wrapped-lead">"January to November, one slide at a time."</p>
    }
    .into_any()
}

fn time(year: &Year) -> AnyView {
    let days = as_float(year.duration_ms) / MS_PER_DAY;
    view! {
        <p class="wrapped-lead">"You listened for"</p>
        <h2 class="wrapped-huge">{plural(minutes(year.duration_ms), "minute")}</h2>
        {(days >= 1.0)
            .then(|| {
                view! {
                    <p class="wrapped-lead">
                        {format!("That is {days:.1} days without a break.")}
                    </p>
                }
            })}
    }
    .into_any()
}

fn songs(year: &Year) -> AnyView {
    view! {
        <p class="wrapped-lead">"You pressed play on"</p>
        <h2 class="wrapped-huge">{plural(year.songs.count, "song")}</h2>
        <p class="wrapped-lead">
            {format!("{} of them different.", grouped(year.songs.differents))}
        </p>
    }
    .into_any()
}

fn artists(year: &Year) -> AnyView {
    // In somebody's first year, every artist is new.
    let with_new = (1..year.artists).contains(&year.new_artists);
    view! {
        <p class="wrapped-lead">"You spent time with"</p>
        <h2 class="wrapped-huge">{plural(year.artists, "artist")}</h2>
        {with_new
            .then(|| {
                view! {
                    <p class="wrapped-lead">
                        {format!("{} of them for the first time.", grouped(year.new_artists))}
                    </p>
                }
            })}
    }
    .into_any()
}

/// The first item large, the others in a list below.
fn ranking(title: &'static str, kind: ItemKind, items: &[TopItem]) -> Option<AnyView> {
    let first = items.first()?;
    let rows = rows(kind, items);
    let (_, images) = name_and_images(kind, first);
    let view = view! {
        <h2 class="wrapped-title">{title}</h2>
        <div class="wrapped-ranking">
            <IdealImage
                class="wrapped-cover wrapped-cover-large"
                images=images.to_vec()
                size=LARGE_COVER
            />
            <ol class="wrapped-rows">{rows}</ol>
        </div>
    };
    Some(view.into_any())
}

fn rows(kind: ItemKind, items: &[TopItem]) -> impl IntoView + use<> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let (name, images) = name_and_images(kind, item);
            let plays = plural(item.count, "play");
            let details = match kind {
                ItemKind::Artist => {
                    format!("{plays} · {}", plural(minutes(item.duration_ms), "minute"))
                }
                ItemKind::Track | ItemKind::Album => format!("{plays} · {}", item.artist.name),
            };
            view! {
                <li class="wrapped-row">
                    <span class="wrapped-rank">{index + 1}</span>
                    <IdealImage class="wrapped-cover" images=images.to_vec() size=COVER />
                    <div class="wrapped-names">
                        <ItemLink
                            kind=kind
                            id=item.id.clone()
                            name=name
                            class="otext wrapped-name"
                        />
                        <span class="otext">{details}</span>
                    </div>
                </li>
            }
        })
        .collect_view()
}

fn name_and_images(kind: ItemKind, item: &TopItem) -> (String, &[Image]) {
    match kind {
        ItemKind::Track => (item.track.name.clone(), &item.album.images),
        ItemKind::Album => (item.album.name.clone(), &item.album.images),
        ItemKind::Artist => (item.artist.name.clone(), &item.artist.images),
    }
}

fn genres(year: &Year) -> Option<AnyView> {
    if year.top_genres.is_empty() {
        return None;
    }
    let genres = year
        .top_genres
        .iter()
        .map(|genre| view! { <li>{genre.clone()}</li> })
        .collect_view();
    let view = view! {
        <h2 class="wrapped-title">"Your top genres"</h2>
        <ol class="wrapped-genres">{genres}</ol>
    };
    Some(view.into_any())
}

fn month_name(year: i32, month: u32, dates: DateWriter) -> Option<String> {
    let day = NaiveDate::from_ymd_opt(year, month, 1)?;
    Some(dates.month_name(day.and_time(NaiveTime::MIN)))
}

fn months(year: &Year, dates: DateWriter) -> Option<AnyView> {
    let most = *year.month_ms.iter().max().filter(|most| **most > 0)?;
    let name = |index: usize| month_name(year.year, u32::try_from(index + 1).ok()?, dates);
    let best = year.month_ms.iter().position(|ms| *ms == most)?;
    let bars = year
        .month_ms
        .iter()
        .enumerate()
        .map(|(index, ms)| {
            let name = name(index).unwrap_or_default();
            let short: String = name.chars().take(3).collect();
            let height = as_float(*ms) / as_float(most) * 100.0;
            view! {
                <li
                    class="wrapped-month"
                    class:wrapped-month-best=index == best
                    title=format!("{name}: {}", hours_and_minutes(*ms))
                >
                    <div class="wrapped-bar-space">
                        <div class="wrapped-bar" style:height=format!("{height:.1}%")></div>
                    </div>
                    <span>{short}</span>
                </li>
            }
        })
        .collect_view();
    let view = view! {
        <p class="wrapped-lead">"Your biggest month was"</p>
        <h2 class="wrapped-huge">{name(best)}</h2>
        <p class="wrapped-lead">{format!("with {} of music.", hours_and_minutes(most))}</p>
        <ol class="wrapped-months">{bars}</ol>
    };
    Some(view.into_any())
}

fn month_songs(year: &Year, dates: DateWriter) -> Option<AnyView> {
    if year.month_songs.is_empty() {
        return None;
    }
    let songs = year
        .month_songs
        .iter()
        .map(|month| {
            let MonthSong {
                month,
                song,
                artist,
                plays,
            } = month.clone();
            let plays = plural(plays, "play");
            let details = match artist {
                Some(artist) => format!("{plays} · {artist}"),
                None => plays,
            };
            view! {
                <li class="wrapped-month-song">
                    <IdealImage class="wrapped-cover" images=song.album.images size=COVER />
                    <div class="wrapped-names">
                        <span class="wrapped-month-name">{month_name(year.year, month, dates)}</span>
                        <ItemLink
                            kind=ItemKind::Track
                            id=song.track.id
                            name=song.track.name
                            class="otext wrapped-name"
                        />
                        <span class="otext">{details}</span>
                    </div>
                </li>
            }
        })
        .collect_view();
    let view = view! {
        <h2 class="wrapped-title">"Your song of each month"</h2>
        <ol class="wrapped-month-songs">{songs}</ol>
    };
    Some(view.into_any())
}

fn late_tops(year: &Year, dates: DateWriter) -> Option<AnyView> {
    if year.late_tops.tracks.is_empty() {
        return None;
    }
    let name = |month| month_name(year.year, month, dates).unwrap_or_default();
    let months = format!(
        "{} and {}",
        name(FIRST_LATE_MONTH),
        name(FIRST_LATE_MONTH + 1)
    );
    let view = view! {
        <p class="wrapped-lead">"Lately you loved"</p>
        <h2 class="wrapped-title">{format!("Your top 3 of {months}")}</h2>
        {both_tops(&year.late_tops)}
    };
    Some(view.into_any())
}

fn history(year: &Year) -> Option<AnyView> {
    (!year.years.is_empty()).then(|| view! { <YearHistory years=year.years.clone() /> }.into_any())
}

/// The rankings of the year that the user picks.
#[component]
fn YearHistory(years: Vec<i32>) -> impl IntoView {
    let state = state();
    let picked = RwSignal::new(years.first().copied().unwrap_or_default());
    // Keeps the last year in place until the next one comes.
    let tops = fetched_unless(
        move || Some((state.token(), picked.get())),
        |(token, year)| load_year_tops(token, year),
    );
    let buttons = years
        .into_iter()
        .map(|year| {
            view! {
                <button
                    type="button"
                    class="no-button wrapped-year"
                    aria-pressed=move || (picked.get() == year).to_string()
                    on:click=move |_| picked.set(year)
                >
                    {year}
                </button>
            }
        })
        .collect_view();
    let show = |YearTops { year, tops }: YearTops| {
        view! {
            <p class="wrapped-lead wrapped-history-year">{format!("Your top 5 of {year}")}</p>
            {both_tops(&tops)}
        }
    };
    view! {
        <h2 class="wrapped-title">"Your years in music"</h2>
        <div class="wrapped-years" role="group" aria-label="Pick a year">
            {buttons}
        </div>
        <div class="wrapped-history">
            <Loaded from=tops loading=|| view! { <SpinnerBlock /> } children=show />
        </div>
    }
}

/// Songs and artists next to each other.
fn both_tops(tops: &Tops) -> impl IntoView + use<> {
    view! {
        <div class="wrapped-facts">
            <div class="wrapped-fact">
                <h3>"Songs"</h3>
                <ol class="wrapped-rows">{rows(ItemKind::Track, &tops.tracks)}</ol>
            </div>
            <div class="wrapped-fact">
                <h3>"Artists"</h3>
                <ol class="wrapped-rows">{rows(ItemKind::Artist, &tops.artists)}</ol>
            </div>
        </div>
    }
}

fn habits(year: &Year, dates: DateWriter) -> AnyView {
    let day = year.busiest_day.map(|busiest| {
        let day = dates.day_month_year(busiest.day.and_time(NaiveTime::MIN));
        fact("Biggest day", day, hours_and_minutes(busiest.duration_ms))
    });
    let hour = year.favorite_hour.map(|favorite| {
        let from = dates.hour_of_day(favorite.hour);
        let to = dates.hour_of_day((favorite.hour + 1) % 24);
        let text = "when you listened most".to_owned();
        fact("Favorite hour", format!("{from} – {to}"), text)
    });
    let streak = i64::try_from(year.longest_streak).unwrap_or(i64::MAX);
    let streak = fact(
        "Longest streak",
        plural(streak, "day"),
        "in a row with music".to_owned(),
    );
    let session = year.longest_session.map(|session| {
        let day = dates.day_month_year(to_local(session.started_at));
        let songs = i64::try_from(session.songs).unwrap_or(i64::MAX);
        let text = format!("{} on {day}", plural(songs, "song"));
        fact(
            "Longest session",
            hours_and_minutes(session.length_ms),
            text,
        )
    });
    view! {
        <h2 class="wrapped-title">"How you listened"</h2>
        <div class="wrapped-facts">{day} {hour} {streak} {session}</div>
    }
    .into_any()
}

fn summary(year: &Year) -> AnyView {
    let list = |title: &'static str, kind: ItemKind, items: &[TopItem]| {
        let names = items
            .iter()
            .map(|item| view! { <li class="otext">{name_and_images(kind, item).0}</li> })
            .collect_view();
        view! {
            <div class="wrapped-fact">
                <span>{title}</span>
                <ol class="wrapped-summary-list">{names}</ol>
            </div>
        }
    };
    view! {
        <h2 class="wrapped-title">{format!("Your {} in short", year.year)}</h2>
        <div class="wrapped-facts">
            {list("Top artists", ItemKind::Artist, &year.top_artists)}
            {list("Top songs", ItemKind::Track, &year.top_tracks)}
            {fact(
                "Listened",
                plural(minutes(year.duration_ms), "minute"),
                plural(year.songs.count, "song"),
            )}
            {fact(
                "Discovered",
                plural(year.new_artists, "new artist"),
                format!("out of {}", grouped(year.artists)),
            )}
        </div>
    }
    .into_any()
}

fn fact(title: &'static str, value: String, text: String) -> impl IntoView {
    view! {
        <div class="wrapped-fact">
            <span>{title}</span>
            <strong>{value}</strong>
            <span>{text}</span>
        </div>
    }
}

fn plural(count: i64, thing: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{} {thing}{ending}", grouped(count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_one_and_many() {
        assert_eq!(plural(1, "day"), "1 day");
        assert_eq!(plural(0, "day"), "0 days");
        assert_eq!(plural(51_234, "minute"), "51,234 minutes");
    }
}
