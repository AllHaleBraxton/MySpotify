//! A calendar on which one chooses the first and the last day.

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};
use leptos::prelude::*;

use crate::ui::{
    Icon, Svg,
    dates::{
        self, end_of_day, months_ago, months_later, start_of_day, start_of_month, start_of_week,
        start_of_year,
    },
};

/// The year of Spotify's launch
const FIRST_YEAR: i32 = 2008;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Range {
    pub start: Option<NaiveDateTime>,
    /// Only there when `start` is.
    pub end: Option<NaiveDateTime>,
}

impl Range {
    /// The first click chooses one end, the second click the other.
    fn with(self, date: NaiveDateTime) -> Self {
        match self {
            Self {
                start: Some(start),
                end: None,
            } => Self {
                start: Some(start.min(date)),
                end: Some(start.max(date)),
            },
            _ => Self {
                start: Some(date),
                end: None,
            },
        }
    }

    /// How a day is drawn while the mouse is over `hovered`.
    fn classes(self, date: NaiveDateTime, hovered: Option<NaiveDateTime>) -> String {
        let is_hovered = hovered == Some(date);
        // Until the second click, the range ends at the mouse.
        let shown = match (self.end, hovered) {
            (None, Some(hovered)) => self.with(hovered),
            _ => self,
        };
        let ends = match (self.start, shown) {
            (
                Some(_),
                Self {
                    start: Some(start),
                    end: Some(end),
                },
            ) => Some((start, end)),
            _ => None,
        };
        let between = ends.is_some_and(|(start, end)| (start..=end).contains(&date));
        let mut classes = Vec::new();
        if is_hovered && !between {
            classes.push("range-picker-lonely-hovered");
        }
        if is_hovered {
            classes.push("range-picker-hovering");
        }
        if between {
            classes.push("range-picker-between");
        }
        if ends.is_some_and(|(start, _)| start == date) {
            classes.push("range-picker-start");
        }
        if ends.is_some_and(|(_, end)| end == date) {
            classes.push("range-picker-end");
        }
        classes.join(" ")
    }
}

type Preset = (
    &'static str,
    fn(NaiveDateTime) -> (NaiveDateTime, NaiveDateTime),
);

const PRESETS: [Preset; 11] = [
    ("Previous day", |now| {
        let start = start_of_day(now - TimeDelta::days(1));
        (start, end_of_day(start))
    }),
    ("Previous week", |now| {
        let start = start_of_week(now - TimeDelta::days(7));
        (start, end_of_day(start + TimeDelta::days(6)))
    }),
    ("Previous month", |now| {
        let start = start_of_month(months_ago(now, 1));
        (
            start,
            end_of_day(months_later(start, 1) - TimeDelta::days(1)),
        )
    }),
    ("Previous year", |now| {
        let start = start_of_year(months_ago(now, 12));
        (
            start,
            end_of_day(months_later(start, 12) - TimeDelta::days(1)),
        )
    }),
    ("Last 24 hours", |now| (now - TimeDelta::hours(24), now)),
    ("Last 7 days", |now| (now - TimeDelta::days(7), now)),
    ("Last month", |now| (months_ago(now, 1), now)),
    ("Last 3 months", |now| (months_ago(now, 3), now)),
    ("Last year", |now| (months_ago(now, 12), now)),
    ("Last 2 years", |now| (months_ago(now, 24), now)),
    ("Last 10 years", |now| (months_ago(now, 120), now)),
];

#[component]
pub fn RangePicker(value: RwSignal<Range>) -> impl IntoView {
    view! {
        <div class="range-picker-panel">
            <div class="range-picker-presets">
                {PRESETS
                    .map(|(name, make)| {
                        view! {
                            <button
                                type="button"
                                class="menu-item"
                                on:click=move |_| {
                                    let (start, end) = make(dates::now());
                                    value.set(Range { start: Some(start), end: Some(end) });
                                }
                            >
                                {name}
                            </button>
                        }
                    })
                    .collect_view()}
            </div>
            <Calendar value=value />
        </div>
    }
}

#[component]
fn Calendar(value: RwSignal<Range>) -> impl IntoView {
    let writer = crate::state::state().dates();
    let month = RwSignal::new(start_of_month(dates::now()));
    let choosing_year = RwSignal::new(false);
    let hovered = RwSignal::new(None::<NaiveDateTime>);

    let day = move |day: NaiveDate| {
        let date = day.and_time(NaiveTime::MIN);
        view! {
            <button
                type="button"
                class=move || {
                    let range = value.get().classes(date, hovered.get());
                    format!("no-button range-picker-day {range}")
                }
                aria-label=writer.day_month_year(date)
                on:click=move |_| value.update(|range| *range = range.with(date))
                on:mouseenter=move |_| hovered.set(Some(date))
            >
                {day.day()}
            </button>
        }
    };
    let days = move || {
        let weeks = dates::calendar_weeks(month.get());
        weeks
            .into_iter()
            .map(|week| {
                view! {
                    <div class="calendar-week">{week.into_iter().map(day).collect_view()}</div>
                }
            })
            .collect_view()
    };
    let years = move || {
        let shown = month.get_untracked().year();
        (FIRST_YEAR..=dates::now().year().max(shown))
            .rev()
            .map(|year| {
                view! {
                    <button
                        type="button"
                        class="calendar-year"
                        aria-pressed=(year == shown).to_string()
                        on:click=move |_| {
                            month.update(|month| *month = month.with_year(year).unwrap_or(*month));
                            choosing_year.set(false);
                        }
                    >
                        {year}
                    </button>
                }
            })
            .collect_view()
    };

    view! {
        <div class="calendar range-picker-calendar-root">
            <div class="calendar-header">
                <button
                    type="button"
                    class="calendar-title"
                    aria-label="Choose a year"
                    aria-expanded=move || choosing_year.get().to_string()
                    on:click=move |_| choosing_year.update(|choosing| *choosing = !*choosing)
                >
                    {move || writer.month_name_year(month.get())}
                    <span class="icon-button icon-button-small">
                        <Svg icon=Icon::Dropdown />
                    </span>
                </button>
                <button
                    type="button"
                    class="icon-button"
                    aria-label="Previous month"
                    on:click=move |_| month.update(|month| *month = months_ago(*month, 1))
                >
                    <Svg icon=Icon::Left />
                </button>
                <button
                    type="button"
                    class="icon-button"
                    aria-label="Next month"
                    on:click=move |_| month.update(|month| *month = months_later(*month, 1))
                >
                    <Svg icon=Icon::Right />
                </button>
            </div>
            <Show
                when=move || choosing_year.get()
                fallback=move || {
                    view! {
                        <div class="calendar-week calendar-names" aria-hidden="true">
                            {["S", "M", "T", "W", "T", "F", "S"]
                                .map(|name| view! { <span>{name}</span> })
                                .collect_view()}
                        </div>
                        <div on:mouseleave=move |_| hovered.set(None)>{days}</div>
                    }
                }
            >
                <div class="calendar-years">{years}</div>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2024, 3, day)
            .unwrap_or_default()
            .and_time(NaiveTime::MIN)
    }

    #[test]
    fn two_clicks_make_a_range_in_any_order() {
        let forward = Range::default().with(day(3)).with(day(9));
        let backward = Range::default().with(day(9)).with(day(3));
        assert_eq!(forward, backward);
        assert_eq!((forward.start, forward.end), (Some(day(3)), Some(day(9))));
        // A third click starts again.
        let again = forward.with(day(5));
        assert_eq!((again.start, again.end), (Some(day(5)), None));
    }

    #[test]
    fn days_show_the_range_to_be() {
        let half = Range::default().with(day(5));
        assert!(half.classes(day(4), Some(day(3))).contains("between"));
        assert!(half.classes(day(3), Some(day(3))).contains("start"));
        assert!(half.classes(day(5), Some(day(3))).contains("end"));
        assert_eq!(half.classes(day(6), Some(day(3))), "");
        let lonely = Range::default().classes(day(6), Some(day(6)));
        assert!(lonely.contains("lonely"));
    }

    #[test]
    fn presets_are_whole_periods() {
        let find = |wanted| PRESETS.iter().find(|(name, _)| *name == wanted);
        let now = day(31) + TimeDelta::hours(15);
        let made = |name| find(name).map(|(_, make)| make(now));
        // February 2024 has 29 days, and the 31st does not exist in it.
        let february = NaiveDate::from_ymd_opt(2024, 2, 1).unwrap_or_default();
        let start = february.and_time(NaiveTime::MIN);
        let end = end_of_day(start + TimeDelta::days(28));
        assert_eq!(made("Previous month"), Some((start, end)));
        assert_eq!(made("Previous week"), Some((day(24), end_of_day(day(30)))));
        assert_eq!(made("Previous day"), Some((day(30), end_of_day(day(30)))));
    }
}
