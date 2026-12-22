//! Looks for a newer release of the original project, which this application
//! follows.

use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::Deserialize;
use tokio::{sync::Mutex, time::Instant};

/// The release that this application was ported from.
pub const VERSION: &str = "1.20.1";

const RELEASES: &str = "https://api.github.com/repos/yooooomi/your_spotify/releases";
/// GitHub allows 60 requests per hour without a login.
const CHECK_EVERY: Duration = Duration::from_secs(3600);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    published_at: Option<DateTime<Utc>>,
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
        let newer = match latest_release().await {
            Ok(latest) => latest.is_some_and(|latest| is_newer(&latest, VERSION)),
            Err(error) => {
                tracing::warn!(%error, "cannot look for a new release");
                false
            }
        };
        *last_check = Some((Instant::now(), newer));
        newer
    }
}

async fn latest_release() -> reqwest::Result<Option<String>> {
    let releases: Vec<Release> = Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("your_spotify")
        .build()?
        .get(RELEASES)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(releases
        .into_iter()
        .max_by_key(|release| release.published_at)
        .map(|release| release.tag_name))
}

fn is_newer(version: &str, than: &str) -> bool {
    let parts = |text: &str| {
        text.trim_start_matches('v')
            .split('.')
            .map(|part| part.parse::<u32>().ok())
            .collect::<Option<Vec<_>>>()
    };
    match (parts(version), parts(than)) {
        (Some(version), Some(than)) => version > than,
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
        assert!(is_newer("v2.0", "1.20.1"));
        assert!(!is_newer("1.20.1", "1.20.1"));
        assert!(!is_newer("1.9.9", "1.20.1"));
        assert!(!is_newer("nightly", "1.20.1"));
    }
}
