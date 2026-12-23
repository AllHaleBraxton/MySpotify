//! One module per page or group of pages.

mod account;
mod affinity;
mod benchmarks;
mod dashboard;
mod items;
mod sessions;
mod settings;
mod tops;
mod wrapped;

pub use self::{
    account::{Login, Logout, RegistrationsDisabled},
    affinity::{Affinity, AffinityAlbums, AffinityArtists, AffinitySongs},
    benchmarks::Benchmarks,
    dashboard::{AllStats, Home},
    items::{AlbumStats, ArtistStats, TrackStats},
    sessions::LongestSessions,
    settings::{AccountSettings, AdminSettings, StatisticsSettings},
    tops::{TopAlbums, TopArtists, TopSongs},
    wrapped::Wrapped,
};
