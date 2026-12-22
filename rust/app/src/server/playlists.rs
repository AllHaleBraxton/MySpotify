//! Makes Spotify playlists from statistics.

use chrono::{DateTime, Datelike, Utc};
use icu_calendar::{Date, Iso};
use icu_datetime::{
    DateTimeFormatter,
    fieldsets::{YM, YMD},
    options::{Alignment, YearStyle},
};
use icu_locale_core::{Locale, locale};
use shared::{
    playlist::{Playlist, PlaylistRequest, PlaylistSource, PlaylistTarget},
    stats::{Interval, ItemKind},
    user::User,
};
use validator::Validate;

use super::{
    auth,
    db::{
        affinity, catalog, listening,
        stats::{self, Listener},
    },
    state::AppState,
};
use crate::api::ApiError;

/// From this many days on, an interval is named by its months.
const DAYS_FOR_MONTHS: i64 = 60;

/// The playlists that the user owns, and so can add to.
pub async fn list(state: &AppState, user: &User) -> Result<Vec<Playlist>, ApiError> {
    let playlists = state
        .spotify
        .as_user(&state.db, user.id)
        .playlists()
        .await?;
    Ok(playlists
        .into_iter()
        .filter(|playlist| playlist.owner.id.as_ref() == Some(&user.spotify_id))
        .map(|playlist| Playlist {
            id: playlist.id,
            name: playlist.name,
            images: playlist.images,
        })
        .collect())
}

pub async fn fill(state: &AppState, user: &User, request: PlaylistRequest) -> Result<(), ApiError> {
    request.validate().map_err(|_| ApiError::Malformed)?;
    let format = &user.settings.date_format;
    let (track_ids, default_name) = match request.source {
        PlaylistSource::Top { interval, count } => {
            let listener = Listener::new(user, &state.config.timezone);
            let top = stats::top(&state.db, listener, interval, ItemKind::Track, 0, count).await?;
            (
                top.into_iter().map(|item| item.id).collect(),
                format!("Top songs • {}", interval_name(format, interval)),
            )
        }
        PlaylistSource::Affinity {
            interval,
            count,
            user_ids,
            mode,
        } => {
            auth::require_affinity(state).await?;
            let tracks = affinity::tracks(&state.db, &user_ids, interval, mode, count).await?;
            (
                tracks.into_iter().map(|row| row.item.track.id).collect(),
                name_of_today(format),
            )
        }
        PlaylistSource::Tracks { mut ids } => {
            let mut seen = std::collections::HashSet::new();
            ids.retain(|id| seen.insert(id.clone()));
            (ids, name_of_today(format))
        }
        PlaylistSource::TopOfArtist { artist_id, count } => {
            let artist = catalog::artists(&state.db, std::slice::from_ref(&artist_id))
                .await?
                .remove(&artist_id)
                .ok_or(ApiError::NotFound)?;
            let top = listening::top_tracks_of_artist(&state.db, user.id, &artist_id, count);
            (
                top.await?
                    .into_iter()
                    .map(|row| row.item.track.id)
                    .collect(),
                format!("My top of {}", artist.name),
            )
        }
    };

    let track_ids: Vec<String> = track_ids;
    let client = state.spotify.as_user(&state.db, user.id);
    let playlist_id = match request.target {
        PlaylistTarget::Existing { id } => id,
        PlaylistTarget::New { name } => {
            let name = name.filter(|name| !name.trim().is_empty());
            client
                .create_playlist(&name.unwrap_or(default_name))
                .await?
        }
    };
    Ok(client.add_to_playlist(&playlist_id, &track_ids).await?)
}

fn name_of_today(format: &str) -> String {
    format!("Your Spotify Playlist • {}", day(format, Utc::now()))
}

fn interval_name(format: &str, interval: Interval) -> String {
    let name = if interval.end - interval.start < chrono::Duration::days(DAYS_FOR_MONTHS) {
        day
    } else {
        month
    };
    format!(
        "{} to {}",
        name(format, interval.start),
        name(format, interval.end)
    )
}

/// The user's date format is a language tag, such as `en-GB`. "default" follows
/// the browser, which is not known here.
fn locale_of(format: &str) -> Locale {
    format.parse().unwrap_or(locale!("en-US"))
}

fn day(format: &str, date: DateTime<Utc>) -> String {
    let fields = YMD::short()
        .with_alignment(Alignment::Column)
        .with_year_style(YearStyle::Full);
    let formatted = DateTimeFormatter::try_new(locale_of(format).into(), fields)
        .ok()
        .zip(calendar_date(date))
        .map(|(formatter, date)| formatter.format(&date).to_string());
    formatted.unwrap_or_else(|| date.format("%Y-%m-%d").to_string())
}

fn month(format: &str, date: DateTime<Utc>) -> String {
    let fields = YM::short()
        .with_alignment(Alignment::Column)
        .with_year_style(YearStyle::Full);
    let formatted = DateTimeFormatter::try_new(locale_of(format).into(), fields)
        .ok()
        .zip(calendar_date(date))
        .map(|(formatter, date)| formatter.format(&date).to_string());
    formatted.unwrap_or_else(|| date.format("%Y-%m").to_string())
}

fn calendar_date(date: DateTime<Utc>) -> Option<Date<Iso>> {
    let (month, day) = (
        u8::try_from(date.month()).ok()?,
        u8::try_from(date.day()).ok()?,
    );
    Date::try_new_iso(date.year(), month, day).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_intervals_in_the_users_format() -> Result<(), chrono::ParseError> {
        let interval = |start: &str, end: &str| {
            Ok(Interval {
                start: start.parse()?,
                end: end.parse()?,
            })
        };
        let short = interval("2024-01-05T00:00:00Z", "2024-02-03T00:00:00Z")?;
        let long = interval("2023-01-05T00:00:00Z", "2024-02-03T00:00:00Z")?;
        // Same as `Intl.DateTimeFormat` in Node 24
        for (format, short_name, long_name) in [
            ("default", "01/05/2024 to 02/03/2024", "01/2023 to 02/2024"),
            ("en-GB", "05/01/2024 to 03/02/2024", "01/2023 to 02/2024"),
            ("fr", "05/01/2024 to 03/02/2024", "01/2023 to 02/2024"),
            ("de", "05.01.2024 to 03.02.2024", "01/2023 to 02/2024"),
            (
                "not a tag",
                "01/05/2024 to 02/03/2024",
                "01/2023 to 02/2024",
            ),
        ] {
            assert_eq!(interval_name(format, short), short_name, "{format}");
            assert_eq!(interval_name(format, long), long_name, "{format}");
        }
        Ok(())
    }
}
