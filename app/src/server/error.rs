//! Turns server errors into the ones the browser may see, and into the HTTP
//! answers of the original application.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::{
    api::ApiError,
    server::{mongo_archive::ArchiveError, mongo_import::ImportError, spotify::SpotifyError},
};

impl ApiError {
    pub fn status(self) -> StatusCode {
        match self {
            Self::Malformed
            | Self::UnreadableImport
            | Self::InvalidMongoConnection
            | Self::UnreadableBackup
            | Self::NotYourSpotify
            | Self::OutdatedMongoData
            | Self::UnknownAccount
            | Self::SeveralAccounts
            | Self::CannotHaveZeroAdmin => StatusCode::BAD_REQUEST,
            Self::NotLogged | Self::AffinityNotAllowed => StatusCode::UNAUTHORIZED,
            Self::NotAdmin | Self::PremiumRequired => StatusCode::FORBIDDEN,
            Self::NotFound | Self::NoActiveDevice => StatusCode::NOT_FOUND,
            Self::AlreadyImporting => StatusCode::CONFLICT,
            Self::SpotifyLoginRequired
            | Self::SpotifyBusy
            | Self::Spotify
            | Self::MongoUnreachable => StatusCode::BAD_GATEWAY,
            Self::Internal | Self::Unreachable => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn code(self) -> Option<&'static str> {
        Some(match self {
            Self::NotLogged => "NOT_LOGGED",
            Self::NotAdmin => "NOT_ADMIN",
            Self::AffinityNotAllowed => "AFFINITY_NOT_ALLOWED",
            Self::AlreadyImporting => "ALREADY_IMPORTING",
            Self::CannotHaveZeroAdmin => "CANNOT_HAVE_ZERO_ADMIN",
            Self::UnreadableImport => "IMPORT_INIT_FAILED",
            Self::UnreadableBackup => "BACKUP_UNREADABLE",
            Self::NotYourSpotify => "BACKUP_NOT_YOUR_SPOTIFY",
            Self::OutdatedMongoData => "BACKUP_OUTDATED",
            Self::UnknownAccount => "BACKUP_UNKNOWN_ACCOUNT",
            Self::SeveralAccounts => "BACKUP_SEVERAL_ACCOUNTS",
            Self::SpotifyLoginRequired | Self::SpotifyBusy | Self::Spotify => "SPOTIFY_ERROR",
            _ => return None,
        })
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        let kind = match status {
            StatusCode::BAD_REQUEST => "MALFORMED",
            StatusCode::UNAUTHORIZED => "UNAUTHORIZED",
            StatusCode::FORBIDDEN => "FORBIDDEN",
            StatusCode::NOT_FOUND => return status.into_response(),
            StatusCode::CONFLICT => "CONFLICT",
            _ => "UNKNOWN",
        };
        let body = match self.code() {
            Some(code) => json!({ "type": kind, "code": code }),
            None => json!({ "type": kind }),
        };
        (status, Json(body)).into_response()
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        tracing::error!(%error, "database error");
        Self::Internal
    }
}

impl From<SpotifyError> for ApiError {
    fn from(error: SpotifyError) -> Self {
        match error {
            SpotifyError::Database(error) => error.into(),
            SpotifyError::LoginRequired => Self::SpotifyLoginRequired,
            SpotifyError::InvalidId => Self::Malformed,
            SpotifyError::Refused {
                reason: Some(reason),
                ..
            } if reason == "NO_ACTIVE_DEVICE" => Self::NoActiveDevice,
            SpotifyError::Refused {
                reason: Some(reason),
                ..
            } if reason == "PREMIUM_REQUIRED" => Self::PremiumRequired,
            SpotifyError::RateLimited { .. } => {
                tracing::warn!(%error);
                Self::SpotifyBusy
            }
            _ => {
                tracing::error!(%error, "Spotify request failed");
                Self::Spotify
            }
        }
    }
}

impl From<ImportError> for ApiError {
    fn from(error: ImportError) -> Self {
        match error {
            ImportError::NotYourSpotify => Self::NotYourSpotify,
            ImportError::OutdatedSource => Self::OutdatedMongoData,
            ImportError::UnknownAccount => Self::UnknownAccount,
            ImportError::SeveralAccounts => Self::SeveralAccounts,
            ImportError::InvalidConnectionString => Self::InvalidMongoConnection,
            ImportError::Database(error) => {
                tracing::error!(kind = %mongo_error_kind(&error), "MongoDB cannot be read");
                Self::MongoUnreachable
            }
            ImportError::Archive(ArchiveError::Damaged) => Self::UnreadableBackup,
            ImportError::Archive(error) => {
                tracing::error!(%error, "cannot read from IMPORT_DIR");
                Self::Internal
            }
            ImportError::Target(error) => error.into(),
        }
    }
}

/// The driver's messages can repeat parts of the connection string, so only the
/// kind of error is logged.
pub fn mongo_error_kind(error: &mongodb::error::Error) -> &'static str {
    use mongodb::error::ErrorKind;
    match *error.kind {
        ErrorKind::Authentication { .. } => "wrong user name or password",
        ErrorKind::ServerSelection { .. } => "no server answers",
        ErrorKind::DnsResolve { .. } => "unknown host",
        ErrorKind::Io(_) => "connection lost",
        ErrorKind::Command(_) => "command refused",
        ErrorKind::BsonDeserialization(_) => "unexpected document",
        _ => "other",
    }
}
