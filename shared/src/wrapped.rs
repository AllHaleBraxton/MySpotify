//! Wrapped: a look back at a year of listening.

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    catalog::TrackWithAlbum,
    stats::{HourCount, SongCount, TopItem},
};

/// Wrapped looks at January up to and including November.
pub const MONTHS: usize = 11;

/// The slide about the last two months starts with this one: October.
pub const FIRST_LATE_MONTH: u32 = 10;

/// The year that Wrapped is about on this day, or `None` when it is not shown.
/// To show it in other months, change them here.
pub fn year_shown_on(today: NaiveDate) -> Option<i32> {
    match today.month() {
        12 => Some(today.year()),
        // The year that just ended
        1 => Some(today.year() - 1),
        _ => None,
    }
}

/// Everything is about January to November, in the user's time zone. Plays of
/// blacklisted artists are left out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wrapped {
    pub year: i32,
    pub songs: SongCount,
    pub duration_ms: i64,
    pub artists: i64,
    /// Artists that the user had never played before this year.
    pub new_artists: i64,
    /// By the user's metric, like the pages with rankings.
    pub top_tracks: Vec<TopItem>,
    pub top_artists: Vec<TopItem>,
    pub top_albums: Vec<TopItem>,
    /// Empty when Spotify gave no genres for the artists.
    pub top_genres: Vec<String>,
    /// Milliseconds listened in each month, starting with January.
    pub month_ms: [i64; MONTHS],
    /// The most played song of each month, by number of plays. Months without
    /// plays are left out.
    pub month_songs: Vec<MonthSong>,
    /// October and November together.
    pub late_tops: Tops,
    /// Years with plays, newest first, up to the year that this is about.
    pub years: Vec<i32>,
    pub busiest_day: Option<DayListening>,
    pub favorite_hour: Option<HourCount>,
    /// Most days in a row with at least one song.
    pub longest_streak: usize,
    pub longest_session: Option<LongestSession>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonthSong {
    /// 1 to 11
    pub month: u32,
    pub song: TrackWithAlbum,
    /// Missing when Spotify has not returned the artist yet.
    pub artist: Option<String>,
    pub plays: i64,
}

/// Rankings by the user's metric.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Tops {
    pub tracks: Vec<TopItem>,
    pub artists: Vec<TopItem>,
}

/// January to November of any year, like Wrapped itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YearTops {
    pub year: i32,
    pub tops: Tops,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayListening {
    pub day: NaiveDate,
    pub duration_ms: i64,
}

/// Plays without a break of more than ten minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LongestSession {
    pub started_at: DateTime<Utc>,
    /// Up to the end of the last song.
    pub length_ms: i64,
    pub songs: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_shown_in_december_and_january() {
        let year = |year, month, day| year_shown_on(NaiveDate::from_ymd_opt(year, month, day)?);
        assert_eq!(year(2026, 11, 30), None);
        assert_eq!(year(2026, 12, 1), Some(2026));
        assert_eq!(year(2026, 12, 31), Some(2026));
        assert_eq!(year(2027, 1, 1), Some(2026));
        assert_eq!(year(2027, 1, 31), Some(2026));
        assert_eq!(year(2027, 2, 1), None);
    }
}
