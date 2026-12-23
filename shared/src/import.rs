//! History import jobs.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

text_enum! {
    ImportKind {
        /// Spotify's "Account data" export.
        Privacy = "privacy",
        /// Spotify's "Extended streaming history" export.
        FullPrivacy = "full-privacy",
        /// The database of the original TypeScript application.
        MongoDb = "mongodb",
    }
}

text_enum! {
    ImportStatus {
        Progress = "progress",
        Success = "success",
        Failure = "failure",
        /// Failed, and its files were deleted: it cannot be retried.
        FailureRemoved = "failure-removed",
    }
}

text_enum! {
    /// What a MongoDB import does with accounts whose Spotify id is not known here.
    UnknownAccounts {
        /// Do not start.
        Refuse = "refuse",
        /// Create them.
        Create = "create",
        /// Put the data into the account of the admin who imports. Only for one.
        Mine = "mine",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportJob {
    pub id: Uuid,
    pub user_id: Uuid,
    pub kind: ImportKind,
    pub status: ImportStatus,
    pub total: i32,
    pub current: i32,
    /// Without uploaded files it cannot be retried.
    pub has_files: bool,
    pub created_at: DateTime<Utc>,
}
