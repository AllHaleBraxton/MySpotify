//! The signed login cookie.

use chrono::{DateTime, Duration, Utc};
use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode, errors::Error,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::secret::Secret;

/// After this time one has to log in again, however often the app is used.
const LONGEST: Duration = Duration::days(90);
/// A session is renewed once this part of its validity has passed: every day
/// for one of 30 days.
const RENEWALS: i32 = 30;

/// `userId`, `iat` and `exp` are the same as in the original. Sessions from
/// before version 1.21.0 have no other fields.
#[derive(Serialize, Deserialize)]
struct Claims {
    #[serde(rename = "userId")]
    user_id: Uuid,
    #[serde(default)]
    version: i32,
    /// When the user logged in. Stays the same when the session is renewed.
    login: Option<i64>,
    iat: i64,
    exp: i64,
}

/// A session that a browser showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    pub user_id: Uuid,
    /// Has to be the one of the user, see `users::session_version`.
    pub version: i32,
    login: DateTime<Utc>,
    end: DateTime<Utc>,
}

/// A session for a browser to keep.
#[derive(Debug)]
pub struct NewSession {
    pub token: Secret,
    pub valid_for: std::time::Duration,
}

pub struct Sessions {
    signing: EncodingKey,
    verifying: DecodingKey,
    validation: Validation,
    validity: Duration,
}

impl Sessions {
    pub fn new(key: &Secret, validity: Duration) -> Result<Self, Error> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 0;
        Ok(Self {
            signing: EncodingKey::from_secret(key.expose().as_bytes())?,
            verifying: DecodingKey::from_secret(key.expose().as_bytes())?,
            validation,
            validity,
        })
    }

    pub fn issue(&self, user_id: Uuid, version: i32) -> Result<NewSession, Error> {
        let now = Utc::now();
        self.sign(user_id, version, now, now)
    }

    /// `None` when the session ended, or was not issued by this server.
    pub fn read(&self, token: &str) -> Option<Session> {
        let claims = decode::<Claims>(token, &self.verifying, &self.validation)
            .ok()?
            .claims;
        Some(Session {
            user_id: claims.user_id,
            version: claims.version,
            login: DateTime::from_timestamp(claims.login.unwrap_or(claims.iat), 0)?,
            end: DateTime::from_timestamp(claims.exp, 0)?,
        })
    }

    /// The same session with a later end, or `None` while it is too early.
    pub fn renew(&self, session: &Session) -> Option<Result<NewSession, Error>> {
        self.renew_at(session, Utc::now())
    }

    fn renew_at(&self, session: &Session, now: DateTime<Utc>) -> Option<Result<NewSession, Error>> {
        let gained = self.end(session.login, now) - session.end;
        (gained >= self.validity / RENEWALS && gained >= Duration::seconds(1))
            .then(|| self.sign(session.user_id, session.version, session.login, now))
    }

    fn sign(
        &self,
        user_id: Uuid,
        version: i32,
        login: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<NewSession, Error> {
        let end = self.end(login, now);
        let claims = Claims {
            user_id,
            version,
            login: Some(login.timestamp()),
            iat: now.timestamp(),
            exp: end.timestamp(),
        };
        let token = encode(&Header::new(Algorithm::HS256), &claims, &self.signing)?;
        Ok(NewSession {
            token: Secret::new(token),
            valid_for: (end - now).to_std().unwrap_or_default(),
        })
    }

    fn end(&self, login: DateTime<Utc>, now: DateTime<Utc>) -> DateTime<Utc> {
        // Whoever sets a longer validity wants it.
        (now + self.validity).min(login + LONGEST.max(self.validity))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_its_own_unexpired_sessions() -> Result<(), Error> {
        let key = Secret::random();
        let user = Uuid::new_v4();
        let sessions = Sessions::new(&key, Duration::hours(1))?;
        let token = sessions.issue(user, 3)?.token;
        let read = sessions.read(token.expose());
        assert_eq!(
            read.map(|session| (session.user_id, session.version)),
            Some((user, 3))
        );

        let ended = Sessions::new(&key, Duration::seconds(-1))?.issue(user, 0)?;
        assert_eq!(sessions.read(ended.token.expose()), None);
        let foreign = Sessions::new(&Secret::random(), Duration::hours(1))?.issue(user, 0)?;
        assert_eq!(sessions.read(foreign.token.expose()), None);

        // {"alg":"none"} with the same claims and no signature
        let claims = token.expose().split('.').nth(1).unwrap_or_default();
        let unsigned = format!("eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.{claims}.");
        assert_eq!(sessions.read(&unsigned), None);
        Ok(())
    }

    #[test]
    fn renews_sessions_up_to_a_limit() -> Result<(), Error> {
        let sessions = Sessions::new(&Secret::random(), Duration::days(30))?;
        let login = Utc::now();
        let mut session = Session {
            user_id: Uuid::new_v4(),
            version: 1,
            login,
            end: login + Duration::days(30),
        };
        let early = sessions.renew_at(&session, login + Duration::hours(23));
        assert!(early.is_none());

        // Used every other day
        let mut last_day = 0;
        for day in (2..100).step_by(2) {
            let now = login + Duration::days(day);
            if now >= session.end {
                break;
            }
            last_day = day;
            if let Some(renewed) = sessions.renew_at(&session, now) {
                let valid_for = Duration::from_std(renewed?.valid_for).unwrap_or_default();
                assert!(valid_for <= Duration::days(30));
                session.end = now + valid_for;
            }
        }
        assert_eq!(last_day, 88);
        assert_eq!(session.end, login + LONGEST);
        Ok(())
    }

    #[test]
    fn reads_sessions_of_earlier_versions() -> Result<(), Error> {
        let sessions = Sessions::new(&Secret::random(), Duration::days(30))?;
        let now = Utc::now().timestamp();
        let user = Uuid::new_v4();
        let claims = serde_json::json!({ "userId": user, "iat": now, "exp": now + 3600 });
        let token = encode(&Header::new(Algorithm::HS256), &claims, &sessions.signing)?;
        let session = sessions.read(&token);
        assert_eq!(
            session.map(|old| (old.user_id, old.version)),
            Some((user, 0))
        );
        assert!(session.is_some_and(|old| sessions.renew(&old).is_some()));
        Ok(())
    }
}
