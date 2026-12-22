//! Looks for a newer release of this application.

use std::time::Duration;

use reqwest::{Client, StatusCode};
use semver::Version;
use serde::Deserialize;
use tokio::{sync::Mutex, time::Instant};

/// The version in `Cargo.toml`, which has to be the name of the release.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const RELEASES: &str = "https://api.github.com/repos/AllHaleBraxton/MySpotify/releases";
/// GitHub allows 60 requests per hour without a login.
const CHECK_EVERY: Duration = Duration::from_secs(3600);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

#[derive(Default)]
pub struct Github {
    last_check: Mutex<Option<(Instant, bool)>>,
}

impl Github {
    /// False when GitHub cannot be reached: the check is only a courtesy.
    pub async fn has_newer_release(&self) -> bool {
        let mut last_check = self.last_check.lock().await;
        if let Some((at, newer)) = *last_check
            && at.elapsed() < CHECK_EVERY
        {
            return newer;
        }
        let newer = match releases().await {
            Ok(releases) => releases
                .iter()
                .any(|release| is_newer(&release.tag_name, VERSION)),
            Err(error) => {
                tracing::warn!(%error, "cannot look for a new release");
                false
            }
        };
        *last_check = Some((Instant::now(), newer));
        newer
    }
}

async fn releases() -> reqwest::Result<Vec<Release>> {
    let response = Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("your_spotify")
        .build()?
        .get(RELEASES)
        .send()
        .await?;
    // GitHub's answer for a private repository.
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    response.error_for_status()?.json().await
}

/// Beta versions are only offered to those who already use one.
fn is_newer(version: &str, than: &str) -> bool {
    let parse = |text: &str| Version::parse(text.trim_start_matches('v')).ok();
    match (parse(version), parse(than)) {
        (Some(version), Some(than)) => {
            version > than && (version.pre.is_empty() || !than.pre.is_empty())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_by_number() {
        assert!(is_newer("1.21.0", "1.20.1"));
        assert!(is_newer("1.100.0", "1.20.1"));
        assert!(is_newer("v2.0.0", "1.20.1"));
        assert!(!is_newer("1.20.1", "1.20.1"));
        assert!(!is_newer("1.9.9", "1.20.1"));
        assert!(!is_newer("nightly", "1.20.1"));
    }

    #[test]
    fn offers_betas_only_to_beta_users() {
        assert!(is_newer("1.21.0-beta.1", "1.21.0-beta.0"));
        assert!(is_newer("1.21.0-beta.10", "1.21.0-beta.9"));
        assert!(is_newer("1.21.0", "1.21.0-beta.0"));
        assert!(!is_newer("1.21.0-beta.0", "1.21.0-beta.0"));
        assert!(!is_newer("1.21.0-beta.0", "1.21.0"));
        assert!(!is_newer("1.22.0-beta.0", "1.21.0"));
    }

    #[test]
    fn own_version_can_be_compared() {
        assert!(Version::parse(VERSION).is_ok());
    }
}
