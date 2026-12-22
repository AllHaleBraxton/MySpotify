//! Users, their settings, and instance-wide preferences.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;
use validator::Validate;

text_enum! {
    /// What rankings are based on.
    Metric {
        Number = "number",
        Duration = "duration",
    }
}

text_enum! {
    DarkMode {
        Follow = "follow",
        Dark = "dark",
        Light = "light",
    }
}

text_enum! {
    StatsPeriod {
        Day = "day",
        Week = "week",
        Month = "month",
        Year = "year",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub history_line: bool,
    pub preferred_stats_period: StatsPeriod,
    /// How many items rankings per period contain.
    pub nb_elements: i32,
    pub metric_used: Metric,
    pub dark_mode: DarkMode,
    /// `None` means the server's time zone.
    pub timezone: Option<String>,
    pub date_format: String,
    pub blacklisted_artists: Vec<String>,
}

/// Has no Spotify tokens, so it can be sent to the browser.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub admin: bool,
    pub spotify_id: String,
    pub public_token: Option<String>,
    pub first_listened_at: Option<DateTime<Utc>>,
    pub settings: Settings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: Uuid,
    pub username: String,
    pub admin: bool,
    pub first_listened_at: Option<DateTime<Utc>>,
}

/// Fields that are `None` keep their value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Validate)]
#[serde(default)]
pub struct SettingsUpdate {
    pub history_line: Option<bool>,
    pub preferred_stats_period: Option<StatsPeriod>,
    #[validate(range(min = 5, max = 50))]
    pub nb_elements: Option<i32>,
    pub metric_used: Option<Metric>,
    pub dark_mode: Option<DarkMode>,
    /// `Some(None)` goes back to the server's time zone.
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub timezone: Option<Option<String>>,
    pub date_format: Option<String>,
}

/// Tells an explicit `null` apart from a missing field.
fn present<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(input).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Validate)]
pub struct Rename {
    #[validate(length(min = 2, max = 64))]
    pub new_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalPreferences {
    pub allow_registrations: bool,
    pub allow_affinity: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalPreferencesUpdate {
    pub allow_registrations: Option<bool>,
    pub allow_affinity: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_settings_and_names() {
        let with_elements = |nb_elements| SettingsUpdate {
            nb_elements: Some(nb_elements),
            ..Default::default()
        };
        assert!(SettingsUpdate::default().validate().is_ok());
        assert!(with_elements(5).validate().is_ok());
        assert!(with_elements(51).validate().is_err());

        let named = |name: &str| Rename {
            new_name: name.to_owned(),
        };
        assert!(named("ab").validate().is_ok());
        assert!(named("a").validate().is_err());
    }

    #[test]
    fn clearing_the_timezone_survives_json() -> Result<(), serde_json::Error> {
        let clear = SettingsUpdate {
            timezone: Some(None),
            ..Default::default()
        };
        for update in [clear, SettingsUpdate::default()] {
            let json = serde_json::to_string(&update)?;
            assert_eq!(serde_json::from_str::<SettingsUpdate>(&json)?, update);
        }
        Ok(())
    }

    #[test]
    fn text_enums_use_the_same_text_everywhere() {
        assert_eq!("duration".parse(), Ok(Metric::Duration));
        assert_eq!(serde_json::json!(Metric::Duration), "duration");
        assert!("Duration".parse::<Metric>().is_err());
    }
}
