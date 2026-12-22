//! The signed login cookie.

use chrono::{Duration, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::secret::Secret;

/// Same content as in the original.
#[derive(Serialize, Deserialize)]
struct Claims {
    #[serde(rename = "userId")]
    user_id: Uuid,
    iat: i64,
    exp: i64,
}

pub struct Sessions {
    signing: EncodingKey,
    verifying: DecodingKey,
    validation: Validation,
    validity: Duration,
}

impl Sessions {
    pub fn new(key: &Secret, validity: Duration) -> Result<Self, jsonwebtoken::errors::Error> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 0;
        Ok(Self {
            signing: EncodingKey::from_secret(key.expose().as_bytes())?,
            verifying: DecodingKey::from_secret(key.expose().as_bytes())?,
            validation,
            validity,
        })
    }

    pub fn issue(&self, user_id: Uuid) -> Result<Secret, jsonwebtoken::errors::Error> {
        let now = Utc::now();
        let claims = Claims {
            user_id,
            iat: now.timestamp(),
            exp: (now + self.validity).timestamp(),
        };
        encode(&Header::new(Algorithm::HS256), &claims, &self.signing).map(Secret::new)
    }

    /// `None` when the session ended, or was not issued by this server.
    pub fn user_id(&self, token: &str) -> Option<Uuid> {
        decode::<Claims>(token, &self.verifying, &self.validation)
            .ok()
            .map(|token| token.claims.user_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_its_own_unexpired_sessions() -> Result<(), jsonwebtoken::errors::Error> {
        let key = Secret::random();
        let user = Uuid::new_v4();
        let sessions = Sessions::new(&key, Duration::hours(1))?;
        let token = sessions.issue(user)?;
        assert_eq!(sessions.user_id(token.expose()), Some(user));

        let ended = Sessions::new(&key, Duration::seconds(-1))?.issue(user)?;
        assert_eq!(sessions.user_id(ended.expose()), None);
        let foreign = Sessions::new(&Secret::random(), Duration::hours(1))?.issue(user)?;
        assert_eq!(sessions.user_id(foreign.expose()), None);

        // {"alg":"none"} with the same claims and no signature
        let claims = token.expose().split('.').nth(1).unwrap_or_default();
        let unsigned = format!("eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.{claims}.");
        assert_eq!(sessions.user_id(&unsigned), None);
        Ok(())
    }
}
