//! Dates in the time zone of the browser. Calculations use local time without
//! a zone, so they can be tested; only the text comes from the browser.

use chrono::{
    DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta,
    TimeZone, Timelike, Utc,
};
use leptos::prelude::*;

use crate::state::State;

pub fn to_local(date: DateTime<Utc>) -> NaiveDateTime {
    date.with_timezone(&Local).naive_local()
}

/// When clocks go forward, an hour does not exist. The next one is used.
pub fn to_utc(date: NaiveDateTime) -> DateTime<Utc> {
    Local
        .from_local_datetime(&date)
        .earliest()
        .or_else(|| {
            Local
                .from_local_datetime(&(date + TimeDelta::hours(1)))
                .earliest()
        })
        .map_or_else(|| date.and_utc(), |date| date.to_utc())
}

pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

pub fn start_of_day(date: NaiveDateTime) -> NaiveDateTime {
    date.date().and_time(NaiveTime::MIN)
}

pub fn end_of_day(date: NaiveDateTime) -> NaiveDateTime {
    start_of_day(date) + TimeDelta::milliseconds(86_399_999)
}

/// Weeks start on Sunday, as in the original.
pub fn start_of_week(date: NaiveDateTime) -> NaiveDateTime {
    let days = date.weekday().num_days_from_sunday();
    start_of_day(date) - TimeDelta::days(days.into())
}

pub fn start_of_month(date: NaiveDateTime) -> NaiveDateTime {
    let day = start_of_day(date);
    day.with_day(1).unwrap_or(day)
}

pub fn start_of_year(date: NaiveDateTime) -> NaiveDateTime {
    let month = start_of_month(date);
    month.with_month(1).unwrap_or(month)
}

/// Goes back by whole months. The 31st becomes the last day of a shorter month.
pub fn months_ago(date: NaiveDateTime, months: u32) -> NaiveDateTime {
    date.checked_sub_months(Months::new(months)).unwrap_or(date)
}

pub fn months_later(date: NaiveDateTime, months: u32) -> NaiveDateTime {
    date.checked_add_months(Months::new(months)).unwrap_or(date)
}

/// The six weeks or fewer that a calendar shows for a month.
pub fn calendar_weeks(month: NaiveDateTime) -> Vec<Vec<NaiveDate>> {
    let first = start_of_month(month);
    let next = months_later(first, 1).date();
    let mut day = start_of_week(first).date();
    let mut weeks = Vec::new();
    while day < next {
        let week = (0..7).filter_map(|days| day.checked_add_days(Days::new(days)));
        weeks.push(week.collect());
        day += TimeDelta::days(7);
    }
    weeks
}

/// Reads dates in links: RFC 3339, or the text that JavaScript makes of a
/// date, which the original application put there.
pub fn parse(text: &str) -> Option<DateTime<Utc>> {
    if let Ok(date) = DateTime::parse_from_rfc3339(text) {
        return Some(date.to_utc());
    }
    let without_zone_name = text.split(" (").next().unwrap_or(text);
    // A plus sign in an address can arrive as a space.
    let restored = without_zone_name.replace("GMT ", "GMT+");
    DateTime::parse_from_str(&restored, "%a %b %d %Y %H:%M:%S GMT%z")
        .ok()
        .map(|date| date.to_utc())
}

/// Writes dates the way the user chose in the settings.
#[derive(Clone, Copy)]
pub struct DateWriter {
    state: State,
}

impl State {
    pub fn dates(self) -> DateWriter {
        DateWriter { state: self }
    }
}

type Part = (&'static str, &'static str);
const MINUTE: Part = ("minute", "2-digit");
const HOUR: Part = ("hour", "2-digit");
const DAY: Part = ("day", "2-digit");
const MONTH: Part = ("month", "2-digit");
const MONTH_NAME: Part = ("month", "long");
const YEAR: Part = ("year", "numeric");

impl DateWriter {
    /// `None` for the language of the browser.
    fn locale(self) -> Option<String> {
        let user = self.state.user.read();
        let Some(user) = user.as_ref() else {
            return Some("en-US".to_owned());
        };
        let format = &user.settings.date_format;
        (!self.state.is_guest() && format != "default").then(|| format.clone())
    }

    fn write(self, date: NaiveDateTime, parts: &[Part]) -> String {
        browser_text(date, self.locale(), parts)
    }

    pub fn hour_of_day(self, hour: i32) -> String {
        let hour = u32::try_from(hour).unwrap_or_default();
        let date = now().with_hour(hour).unwrap_or_else(now);
        self.write(date, &[HOUR])
    }

    pub fn hour(self, date: NaiveDateTime) -> String {
        self.write(date, &[HOUR])
    }

    pub fn day_month(self, date: NaiveDateTime) -> String {
        self.write(date, &[DAY, MONTH])
    }

    pub fn month_name(self, date: NaiveDateTime) -> String {
        self.write(date, &[MONTH_NAME])
    }

    pub fn year(self, date: NaiveDateTime) -> String {
        self.write(date, &[YEAR])
    }

    pub fn month_name_year(self, date: NaiveDateTime) -> String {
        self.write(date, &[MONTH_NAME, YEAR])
    }

    pub fn month_year(self, date: NaiveDateTime) -> String {
        self.write(date, &[MONTH, YEAR])
    }

    pub fn day_month_year(self, date: NaiveDateTime) -> String {
        self.write(date, &[DAY, MONTH, YEAR])
    }

    pub fn hour_day_month_year(self, date: NaiveDateTime) -> String {
        self.write(date, &[HOUR, DAY, MONTH, YEAR])
    }

    pub fn full(self, date: NaiveDateTime) -> String {
        self.write(date, &[MINUTE, HOUR, DAY, MONTH, YEAR])
    }

    /// Without the day if it was in the last 24 hours.
    pub fn listened_at(self, date: DateTime<Utc>) -> String {
        if Utc::now() - date < TimeDelta::days(1) {
            self.write(to_local(date), &[HOUR, MINUTE])
        } else {
            self.full(to_local(date))
        }
    }

    pub fn interval(self, start: DateTime<Utc>, end: DateTime<Utc>) -> String {
        let write = |date| {
            if end - start < TimeDelta::days(60) {
                self.day_month_year(date)
            } else {
                self.month_year(date)
            }
        };
        format!("{} to {}", write(to_local(start)), write(to_local(end)))
    }
}

pub fn hours_and_minutes(ms: i64) -> String {
    let minutes = ms / 60_000;
    match minutes / 60 {
        0 => format!("{minutes} minutes"),
        hours => format!("{hours} hours and {} minutes", minutes % 60),
    }
}

#[cfg(feature = "hydrate")]
fn browser_text(date: NaiveDateTime, locale: Option<String>, parts: &[Part]) -> String {
    let format = |locale: Option<&str>| intl(date, locale, parts).ok().flatten();
    // The server keeps any text as the date format, and unknown ones fail.
    format(locale.as_deref())
        .or_else(|| format(None))
        .unwrap_or_else(|| date.to_string())
}

/// Every step is checked: an exception would stop the whole application.
#[cfg(feature = "hydrate")]
fn intl(
    date: NaiveDateTime,
    locale: Option<&str>,
    parts: &[Part],
) -> Result<Option<String>, wasm_bindgen::JsValue> {
    use js_sys::{Array, Date, Function, Object, Reflect, global};
    use wasm_bindgen::{JsCast, JsValue};

    let options = Object::new();
    for (name, style) in parts {
        Reflect::set(&options, &(*name).into(), &(*style).into())?;
    }
    let locale = locale.map_or(JsValue::UNDEFINED, JsValue::from_str);
    let intl = Reflect::get(&global(), &"Intl".into())?;
    let class: Function = Reflect::get(&intl, &"DateTimeFormat".into())?.dyn_into()?;
    let writer = Reflect::construct(&class, &Array::of2(&locale, &options))?;
    let write: Function = Reflect::get(&writer, &"format".into())?.dyn_into()?;
    let milliseconds = to_utc(date).timestamp_millis() as f64;
    let text = write.call1(&writer, &Date::new(&milliseconds.into()))?;
    Ok(text.as_string())
}

/// The server leaves dates to the browser, so this only appears in tests.
#[cfg(not(feature = "hydrate"))]
fn browser_text(date: NaiveDateTime, _: Option<String>, _: &[Part]) -> String {
    date.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> NaiveDateTime {
        text.parse().unwrap_or_default()
    }

    #[test]
    fn finds_starts_of_periods() {
        // A Wednesday
        let date = at("2025-01-01T15:30:10");
        assert_eq!(start_of_day(date), at("2025-01-01T00:00:00"));
        assert_eq!(end_of_day(date), at("2025-01-01T23:59:59.999"));
        assert_eq!(start_of_week(date), at("2024-12-29T00:00:00"));
        let date = at("2024-08-31T08:00:00");
        assert_eq!(start_of_month(date), at("2024-08-01T00:00:00"));
        assert_eq!(start_of_year(date), at("2024-01-01T00:00:00"));
        assert_eq!(months_ago(date, 6), at("2024-02-29T08:00:00"));
    }

    #[test]
    fn calendars_cover_the_month() {
        let day = |text: &str| at(&format!("{text}T00:00:00")).date();
        let weeks = calendar_weeks(at("2026-12-22T12:00:00"));
        assert_eq!(weeks.len(), 5);
        assert_eq!(weeks[0][0], day("2026-11-29"));
        assert_eq!(weeks[4][6], day("2027-01-02"));
        // Starts on a Sunday and has 28 days.
        assert_eq!(calendar_weeks(at("2026-02-10T00:00:00")).len(), 4);
        assert_eq!(calendar_weeks(at("2026-08-01T00:00:00")).len(), 6);
    }

    #[test]
    fn reads_both_kinds_of_links() {
        let expected = DateTime::from_timestamp(1_735_686_000, 0);
        for text in [
            "2024-12-31T23:00:00+00:00",
            "Wed Jan 01 2025 00:00:00 GMT+0100 (Central European Standard Time)",
            "Wed Jan 01 2025 00:00:00 GMT 0100",
        ] {
            assert_eq!(parse(text), expected, "{text}");
        }
        assert_eq!(parse("2025"), None);
    }

    #[test]
    fn writes_lengths() {
        assert_eq!(hours_and_minutes(59 * 60_000 + 59_999), "59 minutes");
        assert_eq!(hours_and_minutes(125 * 60_000), "2 hours and 5 minutes");
    }
}
