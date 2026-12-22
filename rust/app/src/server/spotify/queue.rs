//! Sends one Spotify request at a time, urgent ones first, and waits when
//! Spotify asks for a pause.

use chrono::{DateTime, Utc};
use reqwest::{RequestBuilder, Response, StatusCode, header::RETRY_AFTER};
use tokio::{
    sync::Mutex,
    time::{Duration, Instant, sleep_until},
};

use super::SpotifyError;

const MAX_RETRIES: u32 = 5;
const DEFAULT_PAUSE: Duration = Duration::from_secs(1);
/// Spotify can ask for a pause of many hours. Requests fail instead of waiting
/// that long, and none are sent until the pause ends.
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// More is not plausible, and could be too large to add to the current time.
const LONGEST_PAUSE: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// Someone is waiting, for example for the login.
    High,
    Normal,
}

#[derive(Debug, Default)]
pub struct Queue {
    /// Normal requests wait here, so that at most one of them is in line for
    /// `turn` and urgent requests overtake the others.
    normal: Mutex<()>,
    /// Held while a request runs. Holds the end of the pause.
    turn: Mutex<Option<Instant>>,
}

impl Queue {
    /// Returns the first answer that is not "429 Too Many Requests".
    pub async fn send(
        &self,
        priority: Priority,
        request: RequestBuilder,
    ) -> Result<Response, SpotifyError> {
        let _normal = match priority {
            Priority::High => None,
            Priority::Normal => Some(self.normal.lock().await),
        };
        let mut pause = self.turn.lock().await;

        let mut retries = 0;
        loop {
            if let Some(end) = *pause {
                let left = end.saturating_duration_since(Instant::now());
                if left > LONGEST_WAIT {
                    return Err(rate_limited(left));
                }
                sleep_until(end).await;
                *pause = None;
            }
            // Only streamed bodies cannot be repeated, and none are sent here.
            let attempt = request
                .try_clone()
                .ok_or(SpotifyError::UnexpectedAnswer("request cannot be repeated"))?;
            let response = attempt.send().await?;
            if response.status() != StatusCode::TOO_MANY_REQUESTS {
                return Ok(response);
            }
            let wait = requested_pause(&response, Utc::now()).min(LONGEST_PAUSE);
            *pause = Some(Instant::now() + wait);
            if retries == MAX_RETRIES {
                return Err(rate_limited(wait));
            }
            retries += 1;
            tracing::warn!(seconds = wait.as_secs(), "Spotify asked for a pause");
        }
    }
}

fn rate_limited(wait: Duration) -> SpotifyError {
    SpotifyError::RateLimited { wait }
}

/// `Retry-After` is a number of seconds or a date.
fn requested_pause(response: &Response, now: DateTime<Utc>) -> Duration {
    let Some(text) = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
    else {
        return DEFAULT_PAUSE;
    };
    if let Ok(seconds) = text.trim().parse() {
        return Duration::from_secs(seconds);
    }
    DateTime::parse_from_rfc2822(text)
        .ok()
        .and_then(|date| (date.to_utc() - now).to_std().ok())
        .unwrap_or(DEFAULT_PAUSE)
}
