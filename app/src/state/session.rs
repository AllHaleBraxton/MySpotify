//! The user whose statistics are shown, and their settings.

use leptos::{prelude::*, task::spawn_local};
use shared::user::{DarkMode, Metric, SettingsUpdate};

use super::State;
use crate::api::{Answer, ApiError, PublicToken, account, playback};

/// The class on `<body>` that picks the colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme(pub DarkMode);

impl Theme {
    pub fn class(self) -> &'static str {
        match self.0 {
            DarkMode::Dark => "dark-vars",
            DarkMode::Light => "light-vars",
            DarkMode::Follow => "follow-vars",
        }
    }
}

impl State {
    /// Sent with every request for statistics.
    pub fn token(self) -> PublicToken {
        self.token.get()
    }

    /// Whether the visitor came with a public link.
    pub fn is_guest(self) -> bool {
        self.token.read().is_some()
    }

    /// For components that are created again when somebody logs in or out.
    pub fn is_guest_untracked(self) -> bool {
        self.token.read_untracked().is_some()
    }

    pub fn theme(self) -> Theme {
        Theme(
            self.user
                .read()
                .as_ref()
                .map_or(DarkMode::Follow, |user| user.settings.dark_mode),
        )
    }

    pub fn metric(self) -> Metric {
        self.user
            .read()
            .as_ref()
            .map_or(Metric::Number, |user| user.settings.metric_used)
    }

    pub fn is_blacklisted(self, artist_id: &str) -> bool {
        self.user.read().as_ref().is_some_and(|user| {
            let blacklisted = &user.settings.blacklisted_artists;
            blacklisted.iter().any(|id| id == artist_id)
        })
    }

    /// Forgets the user in this tab.
    pub fn forget_user(self) {
        self.token.set(None);
        self.user.set(None);
    }

    async fn reload_user(self) -> Answer<()> {
        self.user
            .set(account::me(self.token.get_untracked()).await?);
        Ok(())
    }

    /// Changes one setting. `name` and `value` are for the message.
    fn change_setting(self, update: SettingsUpdate, name: &'static str, value: String) {
        let failed = format!("Could not update {name} to {value}");
        self.change(
            async move {
                account::update_settings(update).await?;
                self.reload_user().await
            },
            failed,
            move |()| self.success(format!("Updated {name} to {value}")),
        );
    }

    pub fn set_timezone(self, timezone: Option<String>) {
        let value = timezone
            .clone()
            .unwrap_or_else(|| "follow backend timezone".to_owned());
        let update = SettingsUpdate {
            timezone: Some(timezone),
            ..Default::default()
        };
        self.change_setting(update, "timezone", value);
    }

    pub fn set_date_format(self, format: String) {
        let update = SettingsUpdate {
            date_format: Some(format.clone()),
            ..Default::default()
        };
        self.change_setting(update, "date format", format);
    }

    pub fn set_metric(self, metric: Metric) {
        let update = SettingsUpdate {
            metric_used: Some(metric),
            ..Default::default()
        };
        self.change_setting(update, "stat measurement", metric.to_string());
    }

    /// Changes the colors at once. Guests only change them for themselves.
    pub fn set_dark_mode(self, dark_mode: DarkMode) {
        self.user.update(|user| {
            if let Some(user) = user {
                user.settings.dark_mode = dark_mode;
            }
        });
        if self.token.read_untracked().is_some() {
            return;
        }
        let update = SettingsUpdate {
            dark_mode: Some(dark_mode),
            ..Default::default()
        };
        self.change(
            account::update_settings(update),
            "Could not sync the dark mode to your profile",
            |()| {},
        );
    }

    pub fn rename(self, name: String) {
        self.change(
            account::change_username(name.clone()),
            format!("Could not rename to {name}"),
            move |()| {
                self.success(format!("Successfully renamed to {name}"));
                self.user.update(|user| {
                    if let Some(user) = user {
                        user.username = name;
                    }
                });
            },
        );
    }

    pub fn generate_public_token(self) {
        self.change(
            account::generate_public_token(),
            "Could not generate a new public token",
            move |token| self.set_public_token(Some(token)),
        );
    }

    pub fn delete_public_token(self) {
        self.change(
            account::delete_public_token(),
            "Could not delete the public token",
            move |()| self.set_public_token(None),
        );
    }

    fn set_public_token(self, token: Option<String>) {
        self.user.update(|user| {
            if let Some(user) = user {
                user.public_token = token;
            }
        });
    }

    pub fn blacklist_artist(self, artist_id: String) {
        self.change(
            async move {
                account::blacklist_artist(artist_id).await?;
                self.reload_user().await
            },
            "Could not blacklist this artist",
            |()| {},
        );
    }

    pub fn unblacklist_artist(self, artist_id: String) {
        self.change(
            async move {
                account::unblacklist_artist(artist_id).await?;
                self.reload_user().await
            },
            "Could not unblacklist this artist",
            |()| {},
        );
    }

    /// Plays a track on the user's active Spotify player.
    pub fn play(self, track_id: String) {
        spawn_local(async move {
            let answer = playback::play(track_id).await;
            self.check(&answer);
            match answer {
                Ok(()) => {}
                Err(ApiError::NoActiveDevice) => {
                    self.info("Could not play the song, no active player detected");
                }
                Err(ApiError::PremiumRequired) => {
                    self.error("You cannot play song from the platform without a premium account")
                }
                Err(_) => self.error("Could not play song"),
            }
        });
    }
}
