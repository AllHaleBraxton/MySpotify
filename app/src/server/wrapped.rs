//! Puts Wrapped together.

use chrono::NaiveDate;
use shared::{
    catalog::TrackWithAlbum,
    stats::{Interval, ItemKind, PerPeriod, Ranking, Session, TimeListened, TimeSplit},
    user::User,
    wrapped::{
        DayListening, FIRST_LATE_MONTH, LongestSession, MONTHS, MonthSong, Tops, Wrapped, YearTops,
        year_shown_on,
    },
};
use sqlx::PgPool;

use super::db::{
    catalog,
    stats::{self, Listener},
    wrapped,
};

const TOP_ITEMS: i64 = 5;
const LATE_TOP_ITEMS: i64 = 3;

/// The year to show to this user now, if any.
pub async fn year_shown(
    db: &PgPool,
    user: &User,
    server_timezone: &str,
) -> sqlx::Result<Option<i32>> {
    let timezone = Listener::new(user, server_timezone).timezone;
    Ok(year_shown_on(wrapped::today(db, timezone).await?))
}

pub async fn load(db: &PgPool, listener: Listener<'_>, year: i32) -> sqlx::Result<Wrapped> {
    let interval = wrapped::interval(db, listener.timezone, year, 1).await?;
    let late =
        wrapped::interval(db, listener.timezone, year, FIRST_LATE_MONTH.cast_signed()).await?;
    let only_first = Listener {
        nb_elements: 1,
        ..listener
    };
    let (totals, tops, top_albums, top_genres, days, hours, sessions, songs, late_tops, years) = tokio::try_join!(
        wrapped::totals(db, listener, interval),
        tops(db, listener, interval, TOP_ITEMS),
        stats::top(db, listener, interval, ItemKind::Album, 0, TOP_ITEMS),
        wrapped::top_genres(db, listener, interval, TOP_ITEMS),
        stats::time_per(db, listener, interval, TimeSplit::Day),
        stats::by_hour(db, listener, interval),
        stats::longest_sessions(db, listener.user_id, interval),
        stats::most_listened_songs(db, only_first, interval, TimeSplit::Month),
        tops(db, listener, late, LATE_TOP_ITEMS),
        wrapped::years(db, listener, interval.end),
    )?;
    let days: Vec<_> = days.iter().filter_map(day_listening).collect();
    Ok(Wrapped {
        year,
        songs: totals.songs,
        duration_ms: totals.duration_ms,
        artists: totals.artists,
        new_artists: totals.new_artists,
        top_tracks: tops.tracks,
        top_artists: tops.artists,
        top_albums,
        top_genres,
        month_ms: per_month(&days),
        month_songs: month_songs(db, songs).await?,
        late_tops,
        years,
        // The first one of equals
        busiest_day: days.iter().rev().max_by_key(|day| day.duration_ms).copied(),
        favorite_hour: hours.into_iter().rev().max_by_key(|hour| hour.count),
        longest_streak: longest_streak(&days),
        longest_session: sessions.first().and_then(longest_session),
    })
}

/// The rankings of one year, for the slide that looks back.
pub async fn year_tops(db: &PgPool, listener: Listener<'_>, year: i32) -> sqlx::Result<YearTops> {
    let interval = wrapped::interval(db, listener.timezone, year, 1).await?;
    let tops = tops(db, listener, interval, TOP_ITEMS).await?;
    Ok(YearTops { year, tops })
}

async fn tops(
    db: &PgPool,
    listener: Listener<'_>,
    interval: Interval,
    limit: i64,
) -> sqlx::Result<Tops> {
    let (tracks, artists) = tokio::try_join!(
        stats::top(db, listener, interval, ItemKind::Track, 0, limit),
        stats::top(db, listener, interval, ItemKind::Artist, 0, limit),
    )?;
    Ok(Tops { tracks, artists })
}

async fn month_songs(
    db: &PgPool,
    months: Vec<PerPeriod<Ranking<TrackWithAlbum>>>,
) -> sqlx::Result<Vec<MonthSong>> {
    let songs: Vec<_> = months
        .into_iter()
        .filter_map(|month| Some((month.period?.month?, month.value.items.into_iter().next()?)))
        .collect();
    let artist_ids: Vec<_> = songs
        .iter()
        .filter_map(|(_, song)| song.item.track.artist_ids.first().cloned())
        .collect();
    let artists = catalog::artists(db, &artist_ids).await?;
    Ok(songs
        .into_iter()
        .map(|(month, song)| MonthSong {
            month,
            artist: song
                .item
                .track
                .artist_ids
                .first()
                .and_then(|id| artists.get(id))
                .map(|artist| artist.name.clone()),
            song: song.item,
            plays: song.count,
        })
        .collect())
}

fn day_listening(listened: &PerPeriod<TimeListened>) -> Option<DayListening> {
    let period = listened.period?;
    Some(DayListening {
        day: NaiveDate::from_ymd_opt(period.year, period.month?, period.day?)?,
        duration_ms: listened.value.duration_ms,
    })
}

fn per_month(days: &[DayListening]) -> [i64; MONTHS] {
    use chrono::Datelike;
    let mut months = [0; MONTHS];
    for day in days {
        if let Some(month) = months.get_mut(day.day.month0() as usize) {
            *month += day.duration_ms;
        }
    }
    months
}

/// `days` are in order.
fn longest_streak(days: &[DayListening]) -> usize {
    days.chunk_by(|day, next| day.day.succ_opt() == Some(next.day))
        .map(<[_]>::len)
        .max()
        .unwrap_or_default()
}

fn longest_session(session: &Session) -> Option<LongestSession> {
    let (first, last) = (session.plays.first()?, session.plays.last()?);
    Some(LongestSession {
        started_at: first.play.played_at,
        length_ms: session.length_ms + i64::from(last.play.duration_ms),
        songs: session.plays.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_days_in_a_row() {
        let days = |days: &[(u32, u32)]| {
            let day = |&(month, day)| {
                Some(DayListening {
                    day: NaiveDate::from_ymd_opt(2026, month, day)?,
                    duration_ms: 1,
                })
            };
            days.iter().filter_map(day).collect::<Vec<_>>()
        };
        assert_eq!(longest_streak(&[]), 0);
        assert_eq!(longest_streak(&days(&[(5, 1)])), 1);
        // The second streak goes from February into March.
        let two = days(&[(1, 1), (1, 2), (2, 27), (2, 28), (3, 1), (3, 5)]);
        assert_eq!(longest_streak(&two), 3);
        assert_eq!(per_month(&two)[..4], [2, 2, 2, 0]);
    }
}
