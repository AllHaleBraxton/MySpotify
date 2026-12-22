//! Users, their Spotify tokens and their settings.

use std::fmt;

use chrono::{DateTime, Utc};
use shared::user::{Account, Settings, SettingsUpdate, User};
use sqlx::{Acquire, PgConnection, PgExecutor};
use uuid::Uuid;

use super::{parse, repair};

/// Spotify tokens. Kept out of `shared` so that they cannot reach the browser.
#[derive(Clone, PartialEq, Eq)]
pub struct Tokens {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_at: DateTime<Utc>,
}

impl fmt::Debug for Tokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tokens")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// The first user becomes the admin.
pub async fn create(
    db: impl PgExecutor<'_>,
    username: &str,
    spotify_id: &str,
) -> sqlx::Result<Uuid> {
    sqlx::query_scalar!(
        "INSERT INTO users (username, spotify_id, admin)
         VALUES ($1, $2, NOT EXISTS (SELECT 1 FROM users))
         RETURNING id",
        username,
        spotify_id,
    )
    .fetch_one(db)
    .await
}

pub async fn get(db: impl PgExecutor<'_>, id: Uuid) -> sqlx::Result<Option<User>> {
    let row = sqlx::query!(
        r#"SELECT id, username, admin, spotify_id, public_token, first_listened_at, history_line,
                  preferred_stats_period, nb_elements, metric_used, dark_mode, timezone, date_format,
                  ARRAY(
                      SELECT artist_id FROM user_blacklisted_artists
                      WHERE user_id = users.id ORDER BY created_at, artist_id
                  ) AS "blacklisted_artists!"
           FROM users WHERE id = $1"#,
        id,
    )
    .fetch_optional(db)
    .await?;
    row.map(|row| {
        Ok(User {
            id: row.id,
            username: row.username,
            admin: row.admin,
            spotify_id: row.spotify_id,
            public_token: row.public_token,
            first_listened_at: row.first_listened_at,
            settings: Settings {
                history_line: row.history_line,
                preferred_stats_period: parse(&row.preferred_stats_period)?,
                nb_elements: row.nb_elements,
                metric_used: parse(&row.metric_used)?,
                dark_mode: parse(&row.dark_mode)?,
                timezone: row.timezone,
                date_format: row.date_format,
                blacklisted_artists: row.blacklisted_artists,
            },
        })
    })
    .transpose()
}

pub async fn id_by_spotify_id(
    db: impl PgExecutor<'_>,
    spotify_id: &str,
) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar!("SELECT id FROM users WHERE spotify_id = $1", spotify_id)
        .fetch_optional(db)
        .await
}

pub async fn id_by_public_token(
    db: impl PgExecutor<'_>,
    token: &str,
) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar!("SELECT id FROM users WHERE public_token = $1", token)
        .fetch_optional(db)
        .await
}

/// Every user, oldest first.
pub async fn accounts(db: impl PgExecutor<'_>) -> sqlx::Result<Vec<Account>> {
    sqlx::query_as!(
        Account,
        "SELECT id, username, admin, first_listened_at FROM users ORDER BY created_at, id"
    )
    .fetch_all(db)
    .await
}

pub async fn tokens(db: impl PgExecutor<'_>, id: Uuid) -> sqlx::Result<Option<Tokens>> {
    sqlx::query_as!(
        Tokens,
        "SELECT access_token, refresh_token, token_expires_at AS expires_at
         FROM users WHERE id = $1",
        id,
    )
    .fetch_optional(db)
    .await
}

/// Spotify sends a new refresh token only sometimes. Without one, the current
/// one stays valid and is kept.
pub async fn set_tokens(
    db: impl PgExecutor<'_>,
    id: Uuid,
    access_token: &str,
    refresh_token: Option<&str>,
    expires_at: DateTime<Utc>,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE users
         SET access_token = $2, refresh_token = coalesce($3, refresh_token), token_expires_at = $4
         WHERE id = $1",
        id,
        access_token,
        refresh_token,
        expires_at,
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn last_polled_at(
    db: impl PgExecutor<'_>,
    id: Uuid,
) -> sqlx::Result<Option<DateTime<Utc>>> {
    sqlx::query_scalar!("SELECT last_polled_at FROM users WHERE id = $1", id)
        .fetch_optional(db)
        .await
}

pub async fn update_settings(
    db: impl PgExecutor<'_>,
    id: Uuid,
    update: &SettingsUpdate,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE users
         SET history_line = coalesce($2, history_line),
             preferred_stats_period = coalesce($3, preferred_stats_period),
             nb_elements = coalesce($4, nb_elements),
             metric_used = coalesce($5, metric_used),
             dark_mode = coalesce($6, dark_mode),
             timezone = CASE WHEN $7 THEN $8 ELSE timezone END,
             date_format = coalesce($9, date_format)
         WHERE id = $1",
        id,
        update.history_line,
        update.preferred_stats_period.map(|period| period.as_str()),
        update.nb_elements,
        update.metric_used.map(|metric| metric.as_str()),
        update.dark_mode.map(|mode| mode.as_str()),
        update.timezone.is_some(),
        update.timezone.as_ref().and_then(Option::as_deref),
        update.date_format.as_deref(),
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Whether PostgreSQL can compute statistics in this time zone.
pub async fn timezone_exists(db: impl PgExecutor<'_>, name: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1) AS "exists!""#,
        name,
    )
    .fetch_one(db)
    .await
}

pub async fn rename(db: impl PgExecutor<'_>, id: Uuid, username: &str) -> sqlx::Result<()> {
    sqlx::query!("UPDATE users SET username = $2 WHERE id = $1", id, username)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn set_public_token(
    db: impl PgExecutor<'_>,
    id: Uuid,
    token: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE users SET public_token = $2 WHERE id = $1",
        id,
        token
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Returns `false`, and changes nothing, when no admin would be left.
pub async fn set_admin(conn: &mut PgConnection, id: Uuid, admin: bool) -> sqlx::Result<bool> {
    let mut tx = conn.begin().await?;
    // Locking every admin makes concurrent demotions wait for each other.
    let admins = sqlx::query_scalar!("SELECT id FROM users WHERE admin ORDER BY id FOR UPDATE")
        .fetch_all(&mut *tx)
        .await?;
    if !admin && admins == [id] {
        return Ok(false);
    }
    sqlx::query!("UPDATE users SET admin = $2 WHERE id = $1", id, admin)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

/// Hides the plays whose primary artist is `artist_id` from statistics.
pub async fn blacklist_artist(
    conn: &mut PgConnection,
    id: Uuid,
    artist_id: &str,
) -> sqlx::Result<()> {
    let mut tx = conn.begin().await?;
    sqlx::query!(
        "INSERT INTO user_blacklisted_artists (user_id, artist_id) VALUES ($1, $2)
         ON CONFLICT DO NOTHING",
        id,
        artist_id,
    )
    .execute(&mut *tx)
    .await?;
    set_plays_blacklisted(&mut tx, id, artist_id, true).await?;
    tx.commit().await
}

pub async fn unblacklist_artist(
    conn: &mut PgConnection,
    id: Uuid,
    artist_id: &str,
) -> sqlx::Result<()> {
    let mut tx = conn.begin().await?;
    sqlx::query!(
        "DELETE FROM user_blacklisted_artists WHERE user_id = $1 AND artist_id = $2",
        id,
        artist_id,
    )
    .execute(&mut *tx)
    .await?;
    set_plays_blacklisted(&mut tx, id, artist_id, false).await?;
    tx.commit().await
}

async fn set_plays_blacklisted(
    db: &mut PgConnection,
    id: Uuid,
    artist_id: &str,
    blacklisted: bool,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE plays SET blacklisted_by_artist = $3 WHERE user_id = $1 AND primary_artist_id = $2",
        id,
        artist_id,
        blacklisted,
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Deletes the user with all their plays, and the catalog rows nobody else
/// listened to. Returns whether the user existed.
pub async fn delete(conn: &mut PgConnection, id: Uuid) -> sqlx::Result<bool> {
    let mut tx = conn.begin().await?;
    let deleted = sqlx::query!("DELETE FROM users WHERE id = $1", id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if deleted == 1 {
        repair::delete_orphans(&mut tx).await?;
    }
    tx.commit().await?;
    Ok(deleted == 1)
}

/// Removes tokens that no longer work, unless they were replaced meanwhile.
pub async fn forget_tokens(
    db: impl PgExecutor<'_>,
    id: Uuid,
    refresh_token: &str,
) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE users SET access_token = NULL, refresh_token = NULL, token_expires_at = 'epoch'
         WHERE id = $1 AND refresh_token = $2",
        id,
        refresh_token,
    )
    .execute(db)
    .await?;
    Ok(())
}
