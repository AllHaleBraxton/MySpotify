//! Settings from environment variables. See `MIGRATION.md` for the list.

use std::{fmt::Display, path::PathBuf, str::FromStr};

use axum::http::HeaderValue;
use chrono::Duration;
use reqwest::Url;
use tracing::Level;
use uuid::Uuid;

use super::secret::Secret;

const ALL_ORIGINS: &str = "i-want-a-security-vulnerability-and-want-to-allow-all-origins";
const ALL_FRAME_ANCESTORS: &str =
    "i-want-a-security-vulnerability-and-want-to-allow-all-frame-ancestors";

/// Never contains the value, which may be a secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("the environment variable {0} is required")]
    Missing(&'static str),
    #[error("the environment variable {name} is not valid: expected {expected}")]
    Invalid {
        name: &'static str,
        expected: &'static str,
    },
}

#[derive(Debug, Clone)]
pub struct Config {
    /// Where browsers reach the app, without a slash at the end.
    pub public_url: String,
    pub database_url: Secret,
    pub spotify_client_id: String,
    pub spotify_client_secret: Secret,
    /// For users who have not chosen a time zone.
    pub timezone: String,
    pub log_level: Level,
    pub port: Option<u16>,
    /// How long a login lasts without using the app.
    pub session_validity: Duration,
    /// How many Spotify tracks one import remembers.
    pub import_cache_size: usize,
    pub import_dir: PathBuf,
    pub prometheus: Option<Credentials>,
    /// The value for the `frame-ancestors` rule of the pages.
    pub frame_ancestors: String,
    pub cors: AllowedOrigins,
    /// Signs everyone in as this user, without Spotify. For development only.
    pub offline_user: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub struct Credentials {
    pub username: Secret,
    pub password: Secret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllowedOrigins {
    All,
    Only(Vec<HeaderValue>),
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::read(|name| std::env::var(name).ok())
    }

    /// Empty variables count as missing, as compose files often pass them.
    pub fn read(variable: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let optional = |name: &str| {
            variable(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let required = |name: &'static str| optional(name).ok_or(ConfigError::Missing(name));

        let public_url = parse_public_url(&required("PUBLIC_URL")?)?;
        Ok(Self {
            database_url: Secret::new(required("DATABASE_URL")?),
            spotify_client_id: required("SPOTIFY_PUBLIC")?,
            spotify_client_secret: Secret::new(required("SPOTIFY_SECRET")?),
            timezone: optional("TIMEZONE").unwrap_or_else(|| "Europe/Paris".to_owned()),
            log_level: parse(
                "LOG_LEVEL",
                "error, warn, info or debug",
                optional("LOG_LEVEL"),
            )?
            .unwrap_or(Level::INFO),
            port: parse("PORT", "a port number", optional("PORT"))?,
            session_validity: match optional("COOKIE_VALIDITY_MS") {
                Some(text) => parse_duration(&text).ok_or(ConfigError::Invalid {
                    name: "COOKIE_VALIDITY_MS",
                    expected: "a duration such as 1h, 7d or 3600000",
                })?,
                None => Duration::days(30),
            },
            import_cache_size: parse(
                "MAX_IMPORT_CACHE_SIZE",
                "a whole number",
                optional("MAX_IMPORT_CACHE_SIZE"),
            )?
            .unwrap_or(100_000),
            import_dir: optional("IMPORT_DIR")
                .unwrap_or_else(|| "./data/imports".to_owned())
                .into(),
            prometheus: optional("PROMETHEUS_USERNAME")
                .zip(optional("PROMETHEUS_PASSWORD"))
                .map(|(username, password)| Credentials {
                    username: Secret::new(username),
                    password: Secret::new(password),
                }),
            frame_ancestors: parse_frame_ancestors(optional("FRAME_ANCESTORS"))?,
            cors: parse_origins(optional("CORS").as_deref().unwrap_or(&public_url))?,
            offline_user: parse(
                "OFFLINE_DEV_ID",
                "the id of a user",
                optional("OFFLINE_DEV_ID"),
            )?,
            public_url,
        })
    }

    /// `LOG_LEVEL` applies only to this application. Debug messages of the HTTP
    /// client and the database drivers could contain secrets.
    pub fn log_filter(&self) -> String {
        let level = self.log_level;
        format!("warn,app={level},tower_http={level}")
    }

    pub fn is_https(&self) -> bool {
        self.public_url.starts_with("https://")
    }
}

fn parse<T: FromStr>(
    name: &'static str,
    expected: &'static str,
    value: Option<String>,
) -> Result<Option<T>, ConfigError>
where
    T::Err: Display,
{
    value
        .map(|value| value.parse())
        .transpose()
        .map_err(|_| ConfigError::Invalid { name, expected })
}

fn parse_public_url(text: &str) -> Result<String, ConfigError> {
    let invalid = ConfigError::Invalid {
        name: "PUBLIC_URL",
        expected: "an address without a path, such as https://music.example.com",
    };
    match Url::parse(text) {
        Ok(url)
            if matches!(url.scheme(), "http" | "https")
                && url.path() == "/"
                && url.query().is_none()
                && url.username().is_empty() =>
        {
            Ok(url.origin().ascii_serialization())
        }
        _ => Err(invalid),
    }
}

fn parse_origins(text: &str) -> Result<AllowedOrigins, ConfigError> {
    if text == ALL_ORIGINS {
        return Ok(AllowedOrigins::All);
    }
    text.split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(|origin| HeaderValue::from_str(origin.trim_end_matches('/')))
        .collect::<Result<_, _>>()
        .map(AllowedOrigins::Only)
        .map_err(|_| ConfigError::Invalid {
            name: "CORS",
            expected: "origins separated by commas",
        })
}

fn parse_frame_ancestors(value: Option<String>) -> Result<String, ConfigError> {
    let Some(text) = value else {
        return Ok("'none'".to_owned());
    };
    if text == ALL_FRAME_ANCESTORS {
        return Ok("*".to_owned());
    }
    // A semicolon would start another CSP rule.
    if text.contains(';') || HeaderValue::from_str(&text).is_err() {
        return Err(ConfigError::Invalid {
            name: "FRAME_ANCESTORS",
            expected: "addresses separated by commas",
        });
    }
    Ok(text.replace(',', " "))
}

/// Reads what the original accepted through the `ms` package: a number of
/// milliseconds, or a number with a unit.
fn parse_duration(text: &str) -> Option<Duration> {
    let unit_start = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(unit_start);
    let unit_ms = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "ms" | "msec" | "msecs" | "millisecond" | "milliseconds" => 1.0,
        "s" | "sec" | "secs" | "second" | "seconds" => 1e3,
        "m" | "min" | "mins" | "minute" | "minutes" => 6e4,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3.6e6,
        "d" | "day" | "days" => 8.64e7,
        "w" | "week" | "weeks" => 6.048e8,
        "y" | "yr" | "yrs" | "year" | "years" => 3.155_76e10,
        _ => return None,
    };
    let ms = number.parse::<f64>().ok()? * unit_ms;
    // Ten years: long enough for anyone, and far from overflowing dates.
    (1.0..=3.155_76e11)
        .contains(&ms)
        .then(|| Duration::milliseconds(ms as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(extra: &[(&str, &str)]) -> Result<Config, ConfigError> {
        Config::read(|name| {
            let given = extra.iter().rev().find(|(key, _)| *key == name);
            match (given, name) {
                (Some((_, value)), _) => Some((*value).to_owned()),
                (None, "PUBLIC_URL") => Some("https://music.test/".to_owned()),
                (None, "DATABASE_URL") => Some("postgres://me:database-secret@db/x".to_owned()),
                (None, "SPOTIFY_PUBLIC") => Some("client".to_owned()),
                (None, "SPOTIFY_SECRET") => Some("spotify-secret".to_owned()),
                _ => None,
            }
        })
    }

    #[test]
    fn has_the_documented_defaults() -> Result<(), ConfigError> {
        let config = read(&[])?;
        assert_eq!(config.public_url, "https://music.test");
        assert!(config.is_https());
        assert_eq!(config.timezone, "Europe/Paris");
        assert_eq!(config.session_validity, Duration::days(30));
        assert_eq!(config.import_dir, PathBuf::from("./data/imports"));
        assert_eq!(config.frame_ancestors, "'none'");
        assert_eq!(
            config.cors,
            AllowedOrigins::Only(vec![HeaderValue::from_static("https://music.test")])
        );
        assert!(config.prometheus.is_none() && config.offline_user.is_none());
        Ok(())
    }

    #[test]
    fn rejects_missing_and_invalid_values() {
        assert_eq!(
            read(&[("DATABASE_URL", " ")]).err(),
            Some(ConfigError::Missing("DATABASE_URL"))
        );
        for (name, value) in [
            ("PUBLIC_URL", "music.test"),
            ("PUBLIC_URL", "https://music.test/app"),
            ("PORT", "70000"),
            ("COOKIE_VALIDITY_MS", "soon"),
            ("COOKIE_VALIDITY_MS", "0"),
            ("FRAME_ANCESTORS", "https://a.test; script-src *"),
            ("OFFLINE_DEV_ID", "1"),
        ] {
            assert!(
                matches!(
                    read(&[(name, value)]),
                    Err(ConfigError::Invalid { name: found, .. }) if found == name
                ),
                "{name}={value}"
            );
        }
    }

    #[test]
    fn reads_durations_like_the_original() {
        for (text, ms) in [
            ("1h", 3_600_000),
            ("2 days", 172_800_000),
            ("3600000", 3_600_000),
            ("1.5h", 5_400_000),
        ] {
            assert_eq!(parse_duration(text), Some(Duration::milliseconds(ms)));
        }
    }

    #[test]
    fn debug_output_has_no_secrets() -> Result<(), ConfigError> {
        let config = read(&[
            ("PROMETHEUS_USERNAME", "metrics-secret"),
            ("PROMETHEUS_PASSWORD", "metrics-secret"),
        ])?;
        let text = format!("{config:?}");
        assert!(
            text.contains("[hidden]") && !text.contains("-secret"),
            "{text}"
        );
        Ok(())
    }
}
