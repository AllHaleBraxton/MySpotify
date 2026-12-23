//! Copies users, catalog and plays from the MongoDB database of the original
//! TypeScript application, or from a backup of it.
//!
//! The import only reads from its source. It writes in batches and can be run
//! again at any time, for example after a failure or while the old application
//! is still recording: rows that are already here are skipped.

use std::collections::HashMap;

use bson::{Bson, Document, oid::ObjectId};
use chrono::{DateTime, Utc};
use serde_json::Value;
use shared::{
    catalog::{Album, Artist, Image, Track},
    import::UnknownAccounts,
    user::{DarkMode, Metric, StatsPeriod},
};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    db::{
        catalog,
        plays::{self, NewPlay},
        repair, users,
    },
    mongo_archive::ArchiveError,
    mongo_source::Source,
};

/// Small, because the old documents of users can be large.
const USERS_BATCH: usize = 10;
const CATALOG_BATCH: usize = 1000;
const PLAYS_BATCH: usize = 5000;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    // The driver's own message could repeat a password from the string.
    #[error("the MongoDB connection string is not valid")]
    InvalidConnectionString,
    #[error("there is no Your Spotify data in it")]
    NotYourSpotify,
    #[error("update the old application to 1.20.1 and start it once before importing")]
    OutdatedSource,
    #[error("an account has a Spotify id that is not known here")]
    UnknownAccount,
    #[error("more than one account could go into the admin's")]
    SeveralAccounts,
    // As above: driver messages are not repeated.
    #[error("cannot read from MongoDB")]
    Database(#[from] mongodb::error::Error),
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error("cannot write to PostgreSQL: {0}")]
    Target(#[from] sqlx::Error),
}

/// Documents read so far. For a running database, `total` is an estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub current: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub new_users: u64,
    pub new_artists: u64,
    pub new_albums: u64,
    pub new_tracks: u64,
    pub new_plays: u64,
    /// Documents without a required field, and plays of deleted users.
    pub skipped: u64,
}

/// An old account whose data goes into one with another Spotify id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    from_spotify_id: String,
    to_spotify_id: String,
}

/// Decides where accounts go that nobody here has the Spotify id of. Spotify can
/// change the id of a user, so they may still be the same person.
pub async fn match_accounts(
    source: &Source,
    target: &PgPool,
    admin_id: Uuid,
    unknown_accounts: UnknownAccounts,
) -> Result<Option<Redirect>, ImportError> {
    if unknown_accounts == UnknownAccounts::Create {
        return Ok(None);
    }
    let admin = users::get(target, admin_id)
        .await?
        .ok_or(ImportError::UnknownAccount)?;
    let mut unknown = Vec::new();
    let mut has_admin = false;
    let mut batches = source.read("users", USERS_BATCH).await?;
    while let Some(batch) = batches.next().await? {
        for user in batch.iter().filter_map(OldUser::read) {
            has_admin |= user.spotify_id == admin.spotify_id;
            let known = users::id_by_spotify_id(target, &user.spotify_id).await?;
            if known.is_none() {
                unknown.push(user.spotify_id);
            }
        }
    }
    let Some(from_spotify_id) = unknown.pop() else {
        return Ok(None);
    };
    if unknown_accounts == UnknownAccounts::Refuse {
        return Err(ImportError::UnknownAccount);
    }
    // Never mixes the plays of two people.
    if has_admin || !unknown.is_empty() {
        return Err(ImportError::SeveralAccounts);
    }
    Ok(Some(Redirect {
        from_spotify_id,
        to_spotify_id: admin.spotify_id,
    }))
}

/// Calls `on_progress` after every batch.
pub async fn run(
    source: &Source,
    target: &PgPool,
    redirect: Option<Redirect>,
    on_progress: impl Fn(Progress),
) -> Result<Report, ImportError> {
    source.check().await?;
    let mut total = 0;
    for name in ["users", "artists", "albums", "tracks", "infos"] {
        total += source.count(name).await?;
    }
    let mut import = Import {
        source,
        target,
        redirect,
        on_progress,
        total,
        current: 0,
        report: Report::default(),
    };

    let user_ids = import.users().await?;
    import.artists().await?;
    import.albums().await?;
    import.tracks().await?;
    import.plays(&user_ids).await?;
    repair::complete_plays(target).await?;
    Ok(import.report)
}

struct Import<'a, F> {
    source: &'a Source,
    target: &'a PgPool,
    redirect: Option<Redirect>,
    on_progress: F,
    total: u64,
    current: u64,
    report: Report,
}

impl<F: Fn(Progress)> Import<'_, F> {
    fn advance(&mut self, documents: usize) {
        self.current += documents as u64;
        // Documents can be added while the import runs.
        self.total = self.total.max(self.current);
        (self.on_progress)(Progress {
            current: self.current,
            total: self.total,
        });
    }

    /// Maps documents, and counts those that cannot be mapped.
    fn map_all<T>(&mut self, batch: &[Document], map: impl Fn(&Document) -> Option<T>) -> Vec<T> {
        let rows: Vec<T> = batch.iter().filter_map(map).collect();
        self.report.skipped += (batch.len() - rows.len()) as u64;
        rows
    }

    /// Returns the new id of each imported user, by old id.
    async fn users(&mut self) -> Result<HashMap<ObjectId, Uuid>, ImportError> {
        let mut ids = HashMap::new();
        let mut batches = self.source.read("users", USERS_BATCH).await?;
        while let Some(batch) = batches.next().await? {
            for mut user in self.map_all(&batch, OldUser::read) {
                if let Some(redirect) = &self.redirect
                    && redirect.from_spotify_id == user.spotify_id
                {
                    user.spotify_id = redirect.to_spotify_id.clone();
                }
                ids.insert(user.id, self.store_user(user).await?);
            }
            self.advance(batch.len());
        }
        Ok(ids)
    }

    /// Creates the user, or completes one who already logged in here. Settings
    /// are taken over only the first time, so that later changes are kept.
    /// Tokens, name and admin rights of an existing user never change.
    async fn store_user(&mut self, user: OldUser) -> Result<Uuid, ImportError> {
        let timezone = match user.timezone {
            Some(name) if users::timezone_exists(self.target, &name).await? => Some(name),
            _ => None,
        };
        let mut tx = self.target.begin().await?;
        let known = users::id_by_spotify_id(&mut *tx, &user.spotify_id)
            .await?
            .is_some();
        let stored = sqlx::query!(
            r#"INSERT INTO users (
                 username, admin, spotify_id, access_token, refresh_token, token_expires_at,
                 last_polled_at, public_token, first_listened_at, history_line,
                 preferred_stats_period, nb_elements, metric_used, dark_mode, timezone, date_format,
                 created_at, mongo_imported_at
               )
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, now())
               ON CONFLICT (spotify_id) DO UPDATE SET (
                 public_token, history_line, preferred_stats_period, nb_elements, metric_used,
                 dark_mode, timezone, date_format, mongo_imported_at
               ) = (
                 SELECT coalesce(users.public_token, excluded.public_token), excluded.history_line,
                        excluded.preferred_stats_period, excluded.nb_elements, excluded.metric_used,
                        excluded.dark_mode, excluded.timezone, excluded.date_format,
                        excluded.mongo_imported_at
                 WHERE users.mongo_imported_at IS NULL
                 UNION ALL
                 SELECT users.public_token, users.history_line, users.preferred_stats_period,
                        users.nb_elements, users.metric_used, users.dark_mode, users.timezone,
                        users.date_format, users.mongo_imported_at
                 WHERE users.mongo_imported_at IS NOT NULL
               )
               RETURNING id, mongo_imported_at = now() AS "first_import!""#,
            user.username,
            user.admin,
            user.spotify_id,
            user.access_token,
            user.refresh_token,
            user.token_expires_at,
            user.last_polled_at,
            user.public_token,
            user.first_listened_at,
            user.history_line,
            user.preferred_stats_period.as_str(),
            user.nb_elements,
            user.metric_used.as_str(),
            user.dark_mode.as_str(),
            timezone,
            user.date_format,
            user.created_at,
        )
        .fetch_one(&mut *tx)
        .await?;
        if stored.first_import {
            for artist_id in &user.blacklisted_artists {
                users::blacklist_artist(&mut tx, stored.id, artist_id).await?;
            }
        }
        tx.commit().await?;
        self.report.new_users += u64::from(!known);
        Ok(stored.id)
    }

    async fn artists(&mut self) -> Result<(), ImportError> {
        let mut batches = self.source.read("artists", CATALOG_BATCH).await?;
        while let Some(batch) = batches.next().await? {
            let artists = self.map_all(&batch, read_artist);
            let mut conn = self.target.acquire().await?;
            self.report.new_artists += catalog::insert_artists(&mut conn, &artists).await?;
            self.advance(batch.len());
        }
        Ok(())
    }

    async fn albums(&mut self) -> Result<(), ImportError> {
        let mut batches = self.source.read("albums", CATALOG_BATCH).await?;
        while let Some(batch) = batches.next().await? {
            let albums = self.map_all(&batch, read_album);
            let mut conn = self.target.acquire().await?;
            self.report.new_albums += catalog::insert_albums(&mut conn, &albums).await?;
            self.advance(batch.len());
        }
        Ok(())
    }

    async fn tracks(&mut self) -> Result<(), ImportError> {
        let mut batches = self.source.read("tracks", CATALOG_BATCH).await?;
        while let Some(batch) = batches.next().await? {
            let tracks = self.map_all(&batch, read_track);
            let mut conn = self.target.acquire().await?;
            self.report.new_tracks += catalog::insert_tracks(&mut conn, &tracks).await?;
            self.advance(batch.len());
        }
        Ok(())
    }

    async fn plays(&mut self, user_ids: &HashMap<ObjectId, Uuid>) -> Result<(), ImportError> {
        let mut batches = self.source.read("infos", PLAYS_BATCH).await?;
        while let Some(batch) = batches.next().await? {
            let new_plays = self.map_all(&batch, |document| read_play(document, user_ids));
            let mut conn = self.target.acquire().await?;
            self.report.new_plays += plays::insert(&mut conn, &new_plays).await?;
            self.advance(batch.len());
        }
        Ok(())
    }
}

struct OldUser {
    id: ObjectId,
    created_at: DateTime<Utc>,
    username: String,
    admin: bool,
    spotify_id: String,
    access_token: Option<String>,
    refresh_token: Option<String>,
    token_expires_at: DateTime<Utc>,
    last_polled_at: DateTime<Utc>,
    public_token: Option<String>,
    first_listened_at: Option<DateTime<Utc>>,
    history_line: bool,
    preferred_stats_period: StatsPeriod,
    nb_elements: i32,
    metric_used: Metric,
    dark_mode: DarkMode,
    timezone: Option<String>,
    date_format: String,
    blacklisted_artists: Vec<String>,
}

impl OldUser {
    fn read(user: &Document) -> Option<Self> {
        let id = user.get_object_id("_id").ok()?;
        let empty = Document::new();
        let settings = user.get_document("settings").unwrap_or(&empty);
        let time = |name| integer(user, name).and_then(DateTime::from_timestamp_millis);
        Some(Self {
            id,
            created_at: DateTime::from_timestamp_millis(id.timestamp().timestamp_millis())?,
            username: text(user, "username")?,
            admin: boolean(user, "admin").unwrap_or(false),
            spotify_id: text(user, "spotifyId")?,
            access_token: text(user, "accessToken"),
            refresh_token: text(user, "refreshToken"),
            token_expires_at: time("expiresIn").unwrap_or_default(),
            last_polled_at: time("lastTimestamp").unwrap_or_default(),
            public_token: text(user, "publicToken"),
            first_listened_at: date(user, "firstListenedAt"),
            history_line: boolean(settings, "historyLine").unwrap_or(true),
            preferred_stats_period: choice(settings, "preferredStatsPeriod")
                .unwrap_or(StatsPeriod::Day),
            nb_elements: small_integer(settings, "nbElements")
                .unwrap_or(10)
                .clamp(5, 50),
            metric_used: choice(settings, "metricUsed").unwrap_or(Metric::Number),
            dark_mode: choice(settings, "darkMode").unwrap_or(DarkMode::Follow),
            timezone: text(settings, "timezone"),
            date_format: text(settings, "dateFormat").unwrap_or_else(|| "default".to_owned()),
            blacklisted_artists: texts(settings, "blacklistedArtists"),
        })
    }
}

fn read_artist(artist: &Document) -> Option<Artist> {
    Some(Artist {
        id: text(artist, "id")?,
        name: any_text(artist, "name"),
        genres: texts(artist, "genres"),
        images: images(artist),
        external_urls: json(
            artist,
            "external_urls",
            || Value::Object(Default::default()),
        ),
        href: any_text(artist, "href"),
        uri: any_text(artist, "uri"),
    })
}

fn read_album(album: &Document) -> Option<Album> {
    Some(Album {
        id: text(album, "id")?,
        name: any_text(album, "name"),
        album_type: any_text(album, "album_type"),
        artist_ids: texts(album, "artists"),
        genres: texts(album, "genres"),
        images: images(album),
        copyrights: json(album, "copyrights", || Value::Array(Vec::new())),
        external_urls: json(album, "external_urls", || Value::Object(Default::default())),
        href: any_text(album, "href"),
        uri: any_text(album, "uri"),
        release_date: any_text(album, "release_date"),
        release_date_precision: any_text(album, "release_date_precision"),
    })
}

fn read_track(track: &Document) -> Option<Track> {
    Some(Track {
        id: text(track, "id")?,
        name: any_text(track, "name"),
        album_id: text(track, "album")?,
        artist_ids: texts(track, "artists"),
        disc_number: small_integer(track, "disc_number").unwrap_or(1),
        track_number: small_integer(track, "track_number").unwrap_or(1),
        duration_ms: small_integer(track, "duration_ms").unwrap_or(0),
        explicit: boolean(track, "explicit").unwrap_or(false),
        is_local: boolean(track, "is_local").unwrap_or(false),
        preview_url: text(track, "preview_url"),
        external_urls: json(track, "external_urls", || Value::Object(Default::default())),
        href: any_text(track, "href"),
        uri: any_text(track, "uri"),
    })
}

fn read_play(play: &Document, user_ids: &HashMap<ObjectId, Uuid>) -> Option<NewPlay> {
    Some(NewPlay {
        user_id: *user_ids.get(&play.get_object_id("owner").ok()?)?,
        track_id: text(play, "id")?,
        album_id: text(play, "albumId"),
        primary_artist_id: text(play, "primaryArtistId"),
        artist_ids: texts(play, "artistIds"),
        duration_ms: small_integer(play, "durationMs").unwrap_or(0),
        played_at: date(play, "played_at")?,
    })
}

// Field readers. MongoDB does not enforce types, so a wrong type counts as a
// missing field.

/// PostgreSQL cannot store NUL characters.
fn without_nul(text: &str) -> String {
    text.replace('\0', "")
}

/// `None` for a missing or empty text.
fn text(document: &Document, name: &str) -> Option<String> {
    document
        .get_str(name)
        .ok()
        .map(without_nul)
        .filter(|text| !text.is_empty())
}

fn any_text(document: &Document, name: &str) -> String {
    text(document, name).unwrap_or_default()
}

fn texts(document: &Document, name: &str) -> Vec<String> {
    let values = document
        .get_array(name)
        .map(Vec::as_slice)
        .unwrap_or_default();
    values
        .iter()
        .filter_map(Bson::as_str)
        .map(without_nul)
        .collect()
}

fn boolean(document: &Document, name: &str) -> Option<bool> {
    document.get_bool(name).ok()
}

/// JavaScript stores large whole numbers as doubles.
fn integer(document: &Document, name: &str) -> Option<i64> {
    match document.get(name)? {
        Bson::Int32(number) => Some(i64::from(*number)),
        Bson::Int64(number) => Some(*number),
        Bson::Double(number) if number.is_finite() => Some(*number as i64),
        _ => None,
    }
}

fn small_integer(document: &Document, name: &str) -> Option<i32> {
    integer(document, name)?.try_into().ok()
}

fn date(document: &Document, name: &str) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp_millis(document.get_datetime(name).ok()?.timestamp_millis())
}

fn choice<T: std::str::FromStr>(document: &Document, name: &str) -> Option<T> {
    document.get_str(name).ok()?.parse().ok()
}

fn json(document: &Document, name: &str, default: impl FnOnce() -> Value) -> Value {
    match document.get(name) {
        None | Some(Bson::Null) => default(),
        Some(value) => value.clone().into_relaxed_extjson(),
    }
}

fn images(document: &Document) -> Vec<Image> {
    let values = document
        .get_array("images")
        .map(Vec::as_slice)
        .unwrap_or_default();
    values
        .iter()
        .filter_map(Bson::as_document)
        .filter_map(|image| {
            Some(Image {
                url: text(image, "url")?,
                height: small_integer(image, "height"),
                width: small_integer(image, "width"),
            })
        })
        .collect()
}
