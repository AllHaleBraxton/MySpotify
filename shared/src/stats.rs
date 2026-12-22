//! Statistics over a user's plays.

use chrono::{DateTime, Datelike, NaiveDateTime, Timelike, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    catalog::{Album, Artist, Track},
    play::Play,
};

/// Both ends are exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interval {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

text_enum! {
    /// How plays are grouped over time.
    TimeSplit {
        All = "all",
        Hour = "hour",
        Day = "day",
        Week = "week",
        Month = "month",
        Year = "year",
    }
}

/// A period in the user's time zone. Only the fields that identify it are set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Period {
    pub year: i32,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub month: Option<u32>,
    /// 0 to 53, starting on Sundays. Days before the first Sunday are week 0.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub week: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub day: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub hour: Option<u32>,
}

impl Period {
    /// `start` is the first local moment of the period.
    pub fn new(split: TimeSplit, start: NaiveDateTime) -> Option<Self> {
        let year = Self {
            year: start.year(),
            ..Self::default()
        };
        let month = Self {
            month: Some(start.month()),
            ..year
        };
        let day = Self {
            day: Some(start.day()),
            ..month
        };
        match split {
            TimeSplit::All => None,
            TimeSplit::Year => Some(year),
            TimeSplit::Month => Some(month),
            TimeSplit::Day => Some(day),
            TimeSplit::Hour => Some(Self {
                hour: Some(start.hour()),
                ..day
            }),
            TimeSplit::Week => {
                let week = (start.ordinal0() + 7 - start.weekday().num_days_from_sunday()) / 7;
                Some(Self {
                    week: Some(week),
                    ..year
                })
            }
        }
    }
}

/// One value per period. `period` is `None` when plays are not split.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerPeriod<T> {
    pub period: Option<Period>,
    #[serde(flatten)]
    pub value: T,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ranking<T> {
    pub items: Vec<Counted<T>>,
}

/// `count` is a number of plays, or milliseconds when the user's metric is duration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Counted<T> {
    pub item: T,
    pub count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SongCount {
    pub count: i64,
    /// Number of different tracks.
    pub differents: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TimeListened {
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AverageReleaseYear {
    pub year: f64,
    pub count: i64,
}

/// How many artists perform on the tracks played.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Featurings {
    /// Plays of tracks with one to five artists.
    pub by_artist_count: [i64; 5],
    pub total_artists: i64,
    pub count: i64,
    pub average: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HourCount {
    /// 0 to 23 in the user's time zone.
    pub hour: i32,
    pub count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HourListening {
    pub hour: i32,
    pub count: i64,
    pub duration_ms: i64,
}

text_enum! {
    ItemKind {
        Track = "track",
        Album = "album",
        Artist = "artist",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopItem {
    pub id: String,
    pub count: i64,
    pub duration_ms: i64,
    /// Number of different tracks played.
    pub differents: i64,
    /// Over every item in the interval, not only the ones returned.
    pub total_count: i64,
    pub total_duration_ms: i64,
    /// For a top album or artist, the track that was played first in the interval.
    pub track: Track,
    pub album: Album,
    pub artist: Artist,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Item {
    Track(Track),
    Album(Album),
    Artist(Artist),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BestOfHour {
    pub hour: i32,
    /// Plays in this hour, not only of the items listed.
    pub total: i64,
    pub items: Vec<Counted<Item>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionPlay {
    pub play: Play,
    /// Silence before this play. `None` for the first play of the interval.
    pub gap_ms: Option<i64>,
    pub track: Option<Track>,
}

/// Plays without a break of more than ten minutes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// From the start of the first play to the start of the last one.
    pub length_ms: i64,
    pub plays: Vec<SessionPlay>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankedItem {
    pub id: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rank {
    /// Zero-based. `None` when the user never played the item.
    pub index: Option<i64>,
    pub is_first: bool,
    pub is_last: bool,
    /// Up to three neighbors, starting one place above the item.
    pub around: Vec<RankedItem>,
}

/// One of the months in which an item was played most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BestPeriod {
    pub period: Period,
    pub count: i64,
    /// Plays of the item over all time.
    pub total: i64,
}

text_enum! {
    /// How the taste of several users is combined.
    AffinityMode {
        Average = "average",
        /// The lowest share among the users, which favors what everyone plays.
        Minima = "minima",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UserShare {
    pub user_id: Uuid,
    pub count: i64,
    /// Plays of the item divided by all plays of the user: 0 to 1.
    pub share: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Affinity<T> {
    pub item: T,
    pub average: f64,
    pub minima: f64,
    pub users: Vec<UserShare>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AffinityTrack {
    pub track: Track,
    pub album: Album,
    pub artist: Artist,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AffinityAlbum {
    pub album: Album,
    pub artist: Artist,
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn week(year: i32, month: u32, day: u32) -> Option<u32> {
        let start = NaiveDate::from_ymd_opt(year, month, day)?.and_hms_opt(0, 0, 0)?;
        Period::new(TimeSplit::Week, start)?.week
    }

    #[test]
    fn weeks_start_on_sunday_and_count_from_zero() {
        // 2023 starts on a Sunday, 2025 on a Wednesday.
        assert_eq!(week(2023, 1, 1), Some(1));
        assert_eq!(week(2025, 1, 1), Some(0));
        assert_eq!(week(2025, 1, 5), Some(1));
        assert_eq!(week(2024, 12, 29), Some(52));
    }
}
