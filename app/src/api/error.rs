//! What can go wrong in a call from the browser. These errors are sent to it,
//! so they carry no details: those are only logged on the server.

use leptos::server_fn::{
    codec::JsonEncoding,
    error::{FromServerFnError, ServerFnErrorErr},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ApiError {
    #[error("The request is not valid.")]
    Malformed,
    #[error("Log in first.")]
    NotLogged,
    #[error("Only an admin can do this.")]
    NotAdmin,
    #[error("Affinity is turned off on this server.")]
    AffinityNotAllowed,
    #[error("An import is already running.")]
    AlreadyImporting,
    #[error("The files are not a Spotify export of this kind.")]
    UnreadableImport,
    #[error("The connection string is not valid.")]
    InvalidMongoConnection,
    #[error("The MongoDB database cannot be reached.")]
    MongoUnreachable,
    #[error("The file is not a complete backup made with mongodump --archive.")]
    UnreadableBackup,
    #[error("There is no Your Spotify data in it.")]
    NotYourSpotify,
    #[error("Update the old application to 1.20.1 and start it once before importing.")]
    OutdatedMongoData,
    #[error(
        "It has an account whose Spotify user ID is not known here. Choose under \"Unknown accounts\" where its data should go, then import again."
    )]
    UnknownAccount,
    #[error(
        "It has more than one account that could go into yours. Add them as new accounts, then merge the right one under Settings, Admin."
    )]
    SeveralAccounts,
    #[error("At least one admin must remain.")]
    CannotHaveZeroAdmin,
    #[error("Not found.")]
    NotFound,
    #[error("Your access to Spotify has ended. Log in again.")]
    SpotifyLoginRequired,
    #[error("Spotify limits how much can be requested. Try again later.")]
    SpotifyBusy,
    #[error("No Spotify player is active.")]
    NoActiveDevice,
    #[error("Spotify allows this only with a premium account.")]
    PremiumRequired,
    #[error("Spotify did not accept the request.")]
    Spotify,
    #[error("The server had a problem.")]
    Internal,
    #[error("The server cannot be reached.")]
    Unreachable,
}

impl FromServerFnError for ApiError {
    type Encoder = JsonEncoding;

    fn from_server_fn_error(error: ServerFnErrorErr) -> Self {
        match error {
            ServerFnErrorErr::Args(_) | ServerFnErrorErr::MissingArg(_) => Self::Malformed,
            ServerFnErrorErr::Request(_) => Self::Unreachable,
            _ => Self::Internal,
        }
    }
}
