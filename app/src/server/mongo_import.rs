//! Copies users, catalog and plays from the MongoDB database of the original
//! TypeScript application.
//!
//! The import only reads from MongoDB. It writes in batches and can be run
//! again at any time, for example after a failure or while the old application
//! is still recording: rows that are already here are skipped.

use std::{collections::HashMap, time::Duration};

use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use mongodb::{
    Client, Database,
    bson::{Bson, Document, doc, oid::ObjectId},
    options::ClientOptions,
};
use serde_json::Value;
use shared::{
    catalog::{Album, Artist, Image, Track},
    user::{DarkMode, Metric, StatsPeriod},
};
use sqlx::PgPool;
use uuid::Uuid;

use super::db::{
    catalog,
    plays::{self, NewPlay},
    repair, users,
};

const DEFAULT_DATABASE: &str = "your_spotify";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// `add_language_to_user`, the last migration of version 1.20.1.
const LAST_SOURCE_MIGRATION: u64 = 1_708_973_485_302;
const CATALOG_BATCH: usize = 1000;
const PLAYS_BATCH: usize = 5000;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    // The driver's own message could repeat a password from the string.
    #[error("the MongoDB connection string is not valid")]
    InvalidConnectionString,
    #[error("this MongoDB database does not contain Your Spotify data")]
    NotYourSpotify,
    #[error("update the old application to 1.20.1 and start it once before importing")]
    OutdatedSource,
    // As above: driver messages are not repeated.
    #[error("cannot read from MongoDB")]
    Source(#[from] mongodb::error::Error),
    #[error("cannot write to PostgreSQL: {0}")]
    Target(#[from] sqlx::Error),
}

/// Documents read so far. `total` is an estimate.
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

/// Connects to the database named in the connection string, or to the original
/// application's default one.
pub async fn connect(connection_string: &str) -> Result<Database, ImportError> {
    let mut options = ClientOptions::parse(connection_string)
        .await
        .map_err(|_| ImportError::InvalidConnectionString)?;
    options.server_selection_timeout = Some(CONNECT_TIMEOUT);
    options.connect_timeout = Some(CONNECT_TIMEOUT);
    let client = Client::with_options(options).map_err(|_| ImportError::InvalidConnectionString)?;
    Ok(client
        .default_database()
        .unwrap_or_else(|| client.database(DEFAULT_DATABASE)))
}

/// Calls `on_progress` after every batch.
pub async fn run(
    source: &Database,
    target: &PgPool,
    on_progress: impl Fn(Progress),
) -> Result<Report, ImportError> {
    check_source(source).await?;
    let mut total = 0;
    for name in ["users", "artists", "albums", "tracks", "infos"] {
        total += source
            .collection::<Document>(name)
            .estimated_document_count()
            .await?;
    }
    let mut import = Import {
        source,
        target,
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

/// Fails unless the database belongs to an up-to-date Your Spotify.
pub async fn check_source(source: &Database) -> Result<(), ImportError> {
    let migrations = source.collection::<Document>("migrations");
    let state = migrations
        .find_one(doc! {})
        .await?
        .ok_or(ImportError::NotYourSpotify)?;
    // Migrations are named `<timestamp>-<name>.js`.
    let last: Option<u64> = state
        .get_str("lastRun")
        .ok()
        .and_then(|name| name.split('-').next())
        .and_then(|timestamp| timestamp.parse().ok());
    if last.is_none_or(|last| last < LAST_SOURCE_MIGRATION) {
        return Err(ImportError::OutdatedSource);
    }
    Ok(())
}

struct Import<'a, F> {
    source: &'a Database,
    target: &'a PgPool,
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
        let mut cursor = self
            .source
            .collection::<Document>("users")
            .find(doc! {})
            .projection(doc! { "tracks": 0 })
            .await?;
        while let Some(document) = cursor.try_next().await? {
            if let Some(user) = OldUser::read(&document) {
                let old_id = user.id;
                ids.insert(old_id, self.store_user(user).await?);
            } else {
                self.report.skipped += 1;
            }
            self.advance(1);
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
        let mut cursor = self.source.collection("artists").find(doc! {}).await?;
        while let Some(batch) = next_batch(&mut cursor, CATALOG_BATCH).await? {
            let artists = self.map_all(&batch, read_artist);
            let mut conn = self.target.acquire().await?;
            self.report.new_artists += catalog::insert_artists(&mut conn, &artists).await?;
            self.advance(batch.len());
        }
        Ok(())
    }

    async fn albums(&mut self) -> Result<(), ImportError> {
        let mut cursor = self.source.collection("albums").find(doc! {}).await?;
        while let Some(batch) = next_batch(&mut cursor, CATALOG_BATCH).await? {
            let albums = self.map_all(&batch, read_album);
            let mut conn = self.target.acquire().await?;
            self.report.new_albums += catalog::insert_albums(&mut conn, &albums).await?;
            self.advance(batch.len());
        }
        Ok(())
    }

    async fn tracks(&mut self) -> Result<(), ImportError> {
        let mut cursor = self.source.collection("tracks").find(doc! {}).await?;
        while let Some(batch) = next_batch(&mut cursor, CATALOG_BATCH).await? {
            let tracks = self.map_all(&batch, read_track);
            let mut conn = self.target.acquire().await?;
            self.report.new_tracks += catalog::insert_tracks(&mut conn, &tracks).await?;
            self.advance(batch.len());
        }
        Ok(())
    }

    async fn plays(&mut self, user_ids: &HashMap<ObjectId, Uuid>) -> Result<(), ImportError> {
        let mut cursor = self.source.collection("infos").find(doc! {}).await?;
        while let Some(batch) = next_batch(&mut cursor, PLAYS_BATCH).await? {
            let new_plays = self.map_all(&batch, |document| read_play(document, user_ids));
            let mut conn = self.target.acquire().await?;
            self.report.new_plays += plays::insert(&mut conn, &new_plays).await?;
            self.advance(batch.len());
        }
        Ok(())
    }
}

/// Up to `size` documents, or `None` at the end.
async fn next_batch(
    cursor: &mut mongodb::Cursor<Document>,
    size: usize,
) -> Result<Option<Vec<Document>>, ImportError> {
    let mut batch = Vec::with_capacity(size);
    while batch.len() < size {
        match cursor.try_next().await? {
            Some(document) => batch.push(document),
            None => break,
        }
    }
    Ok((!batch.is_empty()).then_some(batch))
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
