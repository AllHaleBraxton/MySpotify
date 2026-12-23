-- Logins of an older version than this one have ended. "Log out everywhere" counts it up.
ALTER TABLE users ADD COLUMN session_version integer NOT NULL DEFAULT 0;
