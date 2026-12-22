//! Tables of tracks. The stylesheet leaves out columns in narrow windows.

use leptos::prelude::*;
use shared::{
    catalog::Artist,
    play::HistoryEntry,
    stats::{ItemKind, TopItem},
};

use super::{
    links::{ArtistLinks, ItemLink},
    play_button::PlayButton,
    track_menu::{LongPress, TrackMenu},
};
use crate::{
    numbers::{duration, percent_of},
    state::state,
};

#[component]
pub fn HistoryHeader() -> impl IntoView {
    view! {
        <div class="grid-rowwrapper grid-history row-header">
            <div></div>
            <span class="text text-normal">"Title"</span>
            <span class="text text-normal wide">"Album name"</span>
            <span class="text text-normal medium">"Duration"</span>
            <span class="text text-normal medium">"Listened at"</span>
            <div class="medium"></div>
        </div>
    }
}

#[component]
pub fn HistoryRow(entry: HistoryEntry) -> impl IntoView {
    let writer = state().dates();
    let HistoryEntry { play, details } = entry;
    let (track, album) = (details.track, details.album);
    let images = album.as_ref().map(|album| album.images.clone());
    view! {
        <LongPress track=track.clone() class="grid-rowwrapper grid-history play-button-holder row">
            <PlayButton track_id=track.id.clone() covers=images.unwrap_or_default() />
            <Names
                id=track.id.clone()
                name=track.name.clone()
                kind=ItemKind::Track
                artists=details.artists
            />
            <div class="otext wide">
                {album
                    .map(|album| {
                        view! { <ItemLink kind=ItemKind::Album id=album.id name=album.name /> }
                    })}
            </div>
            <span class="text text-normal medium">{duration(track.duration_ms.into())}</span>
            <span class="text text-normal medium">{writer.listened_at(play.played_at)}</span>
            <div class="medium">
                <TrackMenu track=track />
            </div>
        </LongPress>
    }
}

/// The name of a track or album above its artists
#[component]
pub fn Names(kind: ItemKind, id: String, name: String, artists: Vec<Artist>) -> impl IntoView {
    view! {
        <div class="otext names">
            <div>
                <ItemLink kind=kind id=id name=name />
            </div>
            <div class="subtitle">
                <ArtistLinks artists=artists />
            </div>
        </div>
    }
}

#[component]
pub fn TopTrackHeader() -> impl IntoView {
    view! {
        <div class="grid-rowwrapper grid-songs grid-headline row-header">
            <div></div>
            <div class="text text-normal">"Title"</div>
            <div class="text text-normal wide">"Album name"</div>
            <div class="text text-normal medium">"Duration"</div>
            <div class="text text-normal">"Count"</div>
            <div class="text text-normal medium center">"Total"</div>
            <div class="medium"></div>
        </div>
    }
}

#[component]
pub fn TopTrackRow(index: usize, item: TopItem) -> impl IntoView {
    let totals = totals(&item);
    let (track, album) = (item.track, item.album);
    view! {
        <LongPress track=track.clone() class="grid-rowwrapper grid-songs play-button-holder row">
            <strong class="text text-normal">"#" {index + 1}</strong>
            <PlayButton track_id=track.id.clone() covers=album.images />
            <Names
                id=track.id.clone()
                name=track.name.clone()
                kind=ItemKind::Track
                artists=vec![item.artist]
            />
            <div class="otext wide">
                <ItemLink kind=ItemKind::Album id=album.id name=album.name />
            </div>
            <div class="text text-normal medium">{duration(track.duration_ms.into())}</div>
            {totals}
            <div class="medium">
                <TrackMenu track=track />
            </div>
        </LongPress>
    }
}

/// The two columns with plays and time, and their shares of everything
pub fn totals(item: &TopItem) -> impl IntoView + use<> {
    let count = percent_of(item.count, item.total_count, 2);
    let time = percent_of(item.duration_ms, item.total_duration_ms, 2);
    view! {
        <div class="text text-normal count">
            {item.count} <span class="medium">{format!(" ({count}%)")}</span>
        </div>
        <div class="text text-normal center medium">
            {duration(item.duration_ms)} <span class="wide">{format!(" ({time}%)")}</span>
        </div>
    }
}
