//! What the pages ask the server for. Each function runs on the server; in the
//! browser, calling it sends a request.
//!
//! Functions with a `token` also work for visitors with a public link. It is an
//! argument, and not part of the address, so that it stays out of logs.

mod error;

pub mod account;
pub mod admin;
pub mod affinity;
pub mod catalog;
pub mod imports;
pub mod playback;
pub mod playlists;
pub mod stats;
pub mod tops;
pub mod wrapped;

pub use error::ApiError;

/// Result of every call.
pub type Answer<T> = Result<T, ApiError>;

/// The token of a public link, if the visitor came with one.
pub type PublicToken = Option<String>;
