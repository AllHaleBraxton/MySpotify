//! The time span that all statistics are about.

use chrono::{DateTime, Local, NaiveDateTime, TimeDelta, Utc};
use leptos::prelude::*;
use serde::{Deserialize, Serialize};
use shared::stats::{Interval, TimeSplit};

use super::State;
use crate::ui::dates;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntervalChoice {
    Today,
    ThisWeek,
    ThisMonth,
    ThisYear,
    /// Since the first play of the user.
    All,
    Custom(Interval),
}

/// An interval, and the periods into which charts split it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedInterval {
    pub interval: Interval,
    pub split: TimeSplit,
}

/// What every visit starts with, unless the address says otherwise.
impl Default for IntervalChoice {
    fn default() -> Self {
        Self::ThisMonth
    }
}

impl IntervalChoice {
    /// The ones with a name.
    pub const NAMED: [Self; 5] = [
        Self::Today,
        Self::ThisWeek,
        Self::ThisMonth,
        Self::ThisYear,
        Self::All,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::ThisWeek => "This week",
            Self::ThisMonth => "This month",
            Self::ThisYear => "This year",
            Self::All => "All",
            Self::Custom(_) => "custom",
        }
    }

    /// For sentences such as "less than last year".
    pub fn unit(self) -> &'static str {
        match self {
            Self::Today => "day",
            Self::ThisWeek => "week",
            Self::ThisMonth => "month",
            Self::ThisYear => "year",
            Self::All | Self::Custom(_) => "period",
        }
    }

    /// `now` is local time.
    pub fn resolve(
        self,
        now: NaiveDateTime,
        first_listened_at: Option<DateTime<Utc>>,
    ) -> ResolvedInterval {
        let since = |start: NaiveDateTime, split| ResolvedInterval {
            interval: Interval {
                start: dates::to_utc(start),
                end: dates::to_utc(now),
            },
            split,
        };
        match self {
            Self::Today => since(dates::start_of_day(now), TimeSplit::Hour),
            Self::ThisWeek => since(dates::start_of_week(now), TimeSplit::Day),
            Self::ThisMonth => since(dates::start_of_month(now), TimeSplit::Day),
            Self::ThisYear => since(dates::start_of_year(now), TimeSplit::Month),
            Self::All => {
                let end = dates::to_utc(now);
                let start = first_listened_at.unwrap_or(end) - TimeDelta::days(1);
                Interval { start, end }.into()
            }
            // The last day counts from its start, so that a range of three days
            // is as long as the difference of its dates.
            Self::Custom(interval) => {
                let last_day = dates::start_of_day(dates::to_local(interval.end));
                let end = dates::to_utc(last_day).max(interval.start);
                ResolvedInterval {
                    interval,
                    split: ResolvedInterval::from(Interval { end, ..interval }).split,
                }
            }
        }
    }

    pub fn to_query(self, prefix: &str) -> Vec<(String, String)> {
        match self {
            Self::Custom(Interval { start, end }) => vec![
                (format!("{prefix}type"), "custom".to_owned()),
                (format!("{prefix}start"), start.to_rfc3339()),
                (format!("{prefix}end"), end.to_rfc3339()),
            ],
            named => vec![(format!("{prefix}name"), named.name().to_owned())],
        }
    }

    /// Also reads the links of the original application. Anything unknown
    /// means the default.
    pub fn from_query(prefix: &str, query: impl Fn(&str) -> Option<String>) -> Self {
        let field = |name: &str| query(&format!("{prefix}{name}"));
        if field("type").as_deref() == Some("custom") {
            let date = |name| field(name).as_deref().and_then(dates::parse);
            if let (Some(start), Some(end)) = (date("start"), date("end"))
                && start < end
            {
                return Self::Custom(Interval { start, end });
            }
        }
        let name = field("name");
        Self::NAMED
            .into_iter()
            .find(|choice| Some(choice.name()) == name.as_deref())
            .unwrap_or_default()
    }
}

/// Splits an interval so that charts have a readable number of points.
impl From<Interval> for ResolvedInterval {
    fn from(interval: Interval) -> Self {
        let length = interval.end - interval.start;
        let split = if length <= TimeDelta::days(2) {
            TimeSplit::Hour
        } else if length <= TimeDelta::days(60) {
            TimeSplit::Day
        } else if length <= TimeDelta::days(800) {
            TimeSplit::Month
        } else {
            TimeSplit::Year
        };
        Self { interval, split }
    }
}

impl ResolvedInterval {
    /// The interval of the same length right before this one.
    pub fn previous(self) -> Interval {
        let Interval { start, end } = self.interval;
        let length = end - start;
        Interval {
            start: start - length,
            end: start,
        }
    }
}

impl State {
    fn first_listened_at(self) -> Option<DateTime<Utc>> {
        self.user.read().as_ref()?.first_listened_at
    }

    /// The local time when the page was opened, last updated, or got another
    /// interval.
    pub fn now(self) -> Memo<NaiveDateTime> {
        Memo::new(move |_| {
            self.updates.track();
            self.interval.track();
            Local::now().naive_local()
        })
    }

    /// The chosen interval with its dates. Only the browser asks for them,
    /// because they depend on its time zone.
    pub fn resolved_interval(self) -> Memo<ResolvedInterval> {
        let now = self.now();
        Memo::new(move |_| {
            let choice = self.interval.get();
            choice.resolve(now.get(), self.first_listened_at())
        })
    }

    /// Everything the user ever played.
    pub fn whole_history(self) -> Memo<ResolvedInterval> {
        let now = self.now();
        Memo::new(move |_| IntervalChoice::All.resolve(now.get(), self.first_listened_at()))
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn read(query: &[(String, String)]) -> IntervalChoice {
        IntervalChoice::from_query("g", |name| {
            let (_, value) = query.iter().find(|(key, _)| key == name)?;
            Some(value.clone())
        })
    }

    #[test]
    fn links_keep_the_interval() {
        let interval = Interval {
            start: DateTime::UNIX_EPOCH,
            end: DateTime::UNIX_EPOCH + TimeDelta::milliseconds(86_399_999),
        };
        for choice in IntervalChoice::NAMED
            .into_iter()
            .chain([IntervalChoice::Custom(interval)])
        {
            assert_eq!(read(&choice.to_query("g")), choice);
        }
        // Another prefix belongs to something else.
        assert_eq!(
            read(&IntervalChoice::All.to_query("c")),
            IntervalChoice::ThisMonth
        );
    }

    #[test]
    fn unusable_links_mean_this_month() {
        let custom = |start: &str, end: &str| {
            read(&[
                ("gtype".to_owned(), "custom".to_owned()),
                ("gstart".to_owned(), start.to_owned()),
                ("gend".to_owned(), end.to_owned()),
            ])
        };
        assert_eq!(custom("yesterday", "today"), IntervalChoice::ThisMonth);
        // Ends before it starts.
        assert_eq!(
            custom("2025-01-02T00:00:00Z", "2025-01-01T00:00:00Z"),
            IntervalChoice::ThisMonth
        );
        assert!(matches!(
            custom(
                "Wed Jan 01 2025 00:00:00 GMT+0100 (CET)",
                "Thu Jan 02 2025 23:59:59 GMT+0100 (CET)"
            ),
            IntervalChoice::Custom(_)
        ));
    }

    #[test]
    fn splits_by_length() {
        let days = |days| {
            let end = DateTime::UNIX_EPOCH + TimeDelta::days(days);
            let start = DateTime::UNIX_EPOCH;
            ResolvedInterval::from(Interval { start, end }).split
        };
        assert_eq!(days(2), TimeSplit::Hour);
        assert_eq!(days(3), TimeSplit::Day);
        assert_eq!(days(60), TimeSplit::Day);
        assert_eq!(days(61), TimeSplit::Month);
        assert_eq!(days(800), TimeSplit::Month);
        assert_eq!(days(801), TimeSplit::Year);
    }

    #[test]
    fn compares_with_the_time_before() {
        let start = DateTime::UNIX_EPOCH;
        let interval = Interval {
            start,
            end: start + TimeDelta::days(7),
        };
        let before = ResolvedInterval::from(interval).previous();
        assert_eq!(before.end, start);
        assert_eq!(before.start, start - TimeDelta::days(7));
    }

    #[test]
    fn all_starts_the_day_before_the_first_play() -> Result<(), &'static str> {
        let now = NaiveDate::from_ymd_opt(2025, 6, 1)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .ok_or("no such date")?;
        let first = dates::to_utc(now) - TimeDelta::days(100);
        let all = IntervalChoice::All.resolve(now, Some(first));
        assert_eq!(all.interval.start, first - TimeDelta::days(1));
        assert_eq!(all.split, TimeSplit::Month);
        // Someone who never played anything still gets a valid interval.
        let none = IntervalChoice::All.resolve(now, None).interval;
        assert!(none.start < none.end);
        Ok(())
    }
}
