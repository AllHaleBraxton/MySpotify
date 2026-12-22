//! Parts that several pages use.

mod blacklist_dialog;
mod card;
mod endless;
mod header;
mod history;
mod interval_selector;
mod layout;
mod links;
mod message;
mod more_menu;
mod play_button;
mod playlist_dialog;
mod range_picker;
mod search;
mod selection;
mod sider;
mod stat_cards;
mod stat_charts;
mod track_menu;
mod track_rows;
mod two_lines;

pub use self::{
    blacklist_dialog::BlacklistDialog,
    card::{Card, ChartCard},
    endless::{Endless, EndlessRows},
    header::Header,
    history::History,
    interval_selector::IntervalSelector,
    layout::Layout,
    links::{ArtistLinks, ItemLink},
    message::Message,
    more_menu::MoreMenu,
    play_button::PlayButton,
    playlist_dialog::{CreatePlaylistButton, DEFAULT_COUNT, PlaylistDialog},
    search::Search,
    selection::{Selectable, Selection, SelectionMenu},
    stat_cards::{ArtistsListened, BestArtist, BestSong, SongsListened, TimeListened},
    stat_charts::{
        ArtistDistribution, AverageArtistsPerSong, AverageReleaseDate, BestArtists, BestOfHour,
        DifferentArtistsPer, ListeningByHour, SongsListenedPer, TimeListenedPer, per_hour,
    },
    track_menu::TrackMenu,
    track_rows::{Names, TopTrackHeader, TopTrackRow, totals},
    two_lines::{FullscreenCentered, TwoLines},
};
