//! What one can do with a track: a button for the mouse, and a long press for
//! fingers.

use std::time::Duration;

use leptos::prelude::*;
use shared::catalog::Track;

use crate::{
    state::{PlaylistDraft, state},
    ui::{Align, Dialog, Icon, IconSize, Place, Popover, Svg},
};

const LONG_PRESS: Duration = Duration::from_millis(300);

/// Guests cannot do anything.
#[component]
pub fn TrackMenu(track: Track) -> impl IntoView {
    if state().is_guest_untracked() {
        return view! { <div class="track-options-guest"></div> }.into_any();
    }
    let at = RwSignal::new(None::<Place>);
    let Track { id, name, .. } = track;
    view! {
        <button
            type="button"
            class="icon-button icon-button-small"
            aria-label="What to do with this song"
            aria-haspopup="menu"
            on:click=move |event| {
                event.stop_propagation();
                at.set(Place::below_target(&event));
            }
        >
            <Svg icon=Icon::MoreVertical size=IconSize::Small />
        </button>
        <Popover at=at align=Align::End>
            <strong class="menu-title">{name.clone()}</strong>
            <Actions track_id=id.clone() close=move |()| at.set(None) />
        </Popover>
    }
    .into_any()
}

#[component]
fn Actions(track_id: String, #[prop(into)] close: Callback<()>) -> impl IntoView {
    let state = state();
    let played = track_id.clone();
    view! {
        <button
            type="button"
            class="menu-item only-mobile"
            on:click=move |_| state.play(played.clone())
        >
            "Play"
        </button>
        <button
            type="button"
            class="menu-item"
            on:click=move |_| {
                close.run(());
                state.playlist_draft.set(Some(PlaylistDraft::Tracks(vec![track_id.clone()])));
            }
        >
            "Add to playlist"
        </button>
    }
}

/// Opens the menu of a track when a finger stays on the children.
#[component]
pub fn LongPress(track: Track, class: &'static str, children: Children) -> impl IntoView {
    let open = RwSignal::new(false);
    let is_guest = state().is_guest_untracked();
    let timer = StoredValue::new(None::<TimeoutHandle>);
    let stop = move || {
        if let Some(timer) = timer.try_update_value(Option::take).flatten() {
            timer.clear();
        }
    };
    let start = move || {
        stop();
        if !is_guest {
            let new = set_timeout_with_handle(move || open.set(true), LONG_PRESS);
            timer.set_value(new.ok());
        }
    };
    on_cleanup(stop);
    let Track { id, name, .. } = track;
    view! {
        <div
            class=class
            on:touchstart=move |_| start()
            on:touchmove=move |_| stop()
            on:touchend=move |_| stop()
            on:touchcancel=move |_| stop()
        >
            {children()}
        </div>
        <Dialog title=name wide=true open=open on_close=move |()| open.set(false)>
            <Actions track_id=id.clone() close=move |()| open.set(false) />
        </Dialog>
    }
}
