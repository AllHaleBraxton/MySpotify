//! Turns statistics per period into points without gaps.

use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeDelta, Timelike};
use shared::stats::{Interval, PerPeriod, Period, TimeSplit};

use crate::ui::dates::{
    self, DateWriter, months_later, start_of_day, start_of_month, start_of_year,
};

/// More points than any screen has pixels.
const MAX_SLOTS: usize = 20_000;

/// A period, and what is known about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot<T> {
    pub date: NaiveDateTime,
    pub split: TimeSplit,
    pub value: Option<T>,
}

/// All periods of an interval. `skip_empty` leaves out those without a value,
/// for statistics that have no zero.
pub fn fill<T: Clone>(
    data: &[PerPeriod<T>],
    interval: Interval,
    split: TimeSplit,
    skip_empty: bool,
) -> Vec<Slot<T>> {
    let start = clean(dates::to_local(interval.start), split);
    let end = dates::to_local(interval.end);
    let mut data = data
        .iter()
        .filter_map(|item| Some((date_of(item.period.as_ref()?)?, &item.value)))
        .filter(|(date, _)| (start..=end).contains(date))
        .peekable();
    if data.peek().is_none() {
        return Vec::new();
    }
    if skip_empty {
        return data
            .map(|(date, value)| Slot {
                date,
                split,
                value: Some(value.clone()),
            })
            .collect();
    }
    let mut slots = Vec::new();
    let mut date = start;
    while date <= end && slots.len() < MAX_SLOTS {
        let value = data
            .next_if(|(found, _)| *found == date)
            .map(|(_, value)| value.clone());
        slots.push(Slot { date, split, value });
        date = next(date, split);
    }
    slots
}

fn date_of(period: &Period) -> Option<NaiveDateTime> {
    let day = NaiveDate::from_ymd_opt(
        period.year,
        period.month.unwrap_or(1),
        period.day.unwrap_or(1),
    )?;
    day.and_hms_opt(period.hour.unwrap_or(0), 0, 0)
}

/// The start of the period.
fn clean(date: NaiveDateTime, split: TimeSplit) -> NaiveDateTime {
    match split {
        TimeSplit::Hour => start_of_day(date) + TimeDelta::hours(date.hour().into()),
        TimeSplit::Month => start_of_month(date),
        TimeSplit::Year | TimeSplit::All => start_of_year(date),
        TimeSplit::Day | TimeSplit::Week => start_of_day(date),
    }
}

fn next(date: NaiveDateTime, split: TimeSplit) -> NaiveDateTime {
    match split {
        TimeSplit::Hour => date + TimeDelta::hours(1),
        TimeSplit::Day => date + TimeDelta::days(1),
        TimeSplit::Week => date + TimeDelta::days(7),
        TimeSplit::Month => months_later(date, 1),
        TimeSplit::Year | TimeSplit::All => date.with_year(date.year() + 1).unwrap_or(date),
    }
}

/// For axes.
pub fn short_name(writer: DateWriter, split: TimeSplit, date: NaiveDateTime) -> String {
    match split {
        TimeSplit::Hour => writer.hour(date),
        TimeSplit::Day | TimeSplit::Week => writer.day_month(date),
        TimeSplit::Month => writer.month_name(date),
        TimeSplit::Year | TimeSplit::All => writer.year(date),
    }
}

/// For titles.
pub fn long_name(writer: DateWriter, split: TimeSplit, date: NaiveDateTime) -> String {
    match split {
        TimeSplit::Hour => writer.hour_day_month_year(date),
        TimeSplit::Day | TimeSplit::Week => writer.day_month_year(date),
        TimeSplit::Month => writer.month_name_year(date),
        TimeSplit::Year | TimeSplit::All => writer.year(date),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i32, month: u32, day: u32, hour: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(year, month, day)
            .and_then(|day| day.and_hms_opt(hour, 0, 0))
            .unwrap_or_default()
    }

    fn per(split: TimeSplit, date: NaiveDateTime, value: i32) -> PerPeriod<i32> {
        PerPeriod {
            period: Period::new(split, date),
            value,
        }
    }

    fn interval(start: NaiveDateTime, end: NaiveDateTime) -> Interval {
        Interval {
            start: dates::to_utc(start),
            end: dates::to_utc(end),
        }
    }

    #[test]
    fn fills_gaps_and_ends() {
        let split = TimeSplit::Month;
        let data = [
            // Before the interval, as for the first partial month
            per(split, at(2023, 10, 1, 0), 9),
            per(split, at(2023, 12, 1, 0), 1),
            per(split, at(2024, 2, 1, 0), 2),
        ];
        let interval = interval(at(2023, 11, 30, 5), at(2024, 3, 31, 7));
        let slots = fill(&data, interval, split, false);
        let values: Vec<_> = slots.iter().map(|slot| slot.value).collect();
        assert_eq!(values, [None, Some(1), None, Some(2), None]);
        assert_eq!(slots[1].date, at(2023, 12, 1, 0));

        let slots = fill(&data, interval, split, true);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[1].value, Some(2));
    }

    #[test]
    fn hours_start_within_a_day() {
        let split = TimeSplit::Hour;
        let data = [per(split, at(2024, 5, 6, 1), 4)];
        let interval = interval(at(2024, 5, 5, 23), at(2024, 5, 6, 2));
        let slots = fill(&data, interval, split, false);
        assert_eq!(slots.len(), 4);
        assert_eq!(slots[2].value, Some(4));
    }

    #[test]
    fn nothing_makes_no_points() {
        let interval = interval(at(2024, 1, 1, 0), at(2024, 2, 1, 0));
        assert!(fill::<i32>(&[], interval, TimeSplit::Day, false).is_empty());
    }
}
