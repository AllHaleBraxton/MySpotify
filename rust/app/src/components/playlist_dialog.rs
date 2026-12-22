//! Fills a new or existing Spotify playlist with the chosen tracks.

use leptos::prelude::*;
use shared::playlist::PlaylistTarget;

use crate::{
    state::{PlaylistDraft, state},
    ui::{Dialog, IdealImage, LoadingButton, Select},
};

pub const DEFAULT_COUNT: i64 = 50;
const COUNTS: [i64; 4] = [10, 25, 50, 100];

/// Open while the state has a draft of a playlist.
#[component]
pub fn PlaylistDialog() -> impl IntoView {
    let state = state();
    let open = Memo::new(move |_| state.playlist_draft.read().is_some());
    Effect::new(move |_| {
        if open.get() && state.playlists.read_untracked().is_none() {
            state.load_playlists();
        }
    });
    view! {
        <Dialog
            title="Add to a playlist"
            open=open
            on_close=move |()| state.playlist_draft.set(None)
        >
            <Form />
        </Dialog>
    }
}

/// Exists only while the dialog is open, so it always starts empty.
#[component]
fn Form() -> impl IntoView {
    let state = state();
    let existing = RwSignal::new(false);
    let name = RwSignal::new(String::new());
    let playlist_id = RwSignal::new(None::<String>);
    let loading = RwSignal::new(false);
    let proposed = state
        .playlist_draft
        .read_untracked()
        .as_ref()
        .and_then(PlaylistDraft::count);
    let count = RwSignal::new(proposed.unwrap_or(DEFAULT_COUNT));

    let target = move || {
        if existing.get() {
            playlist_id.get().map(|id| PlaylistTarget::Existing { id })
        } else {
            let name = name.read().trim().to_owned();
            (!name.is_empty()).then_some(PlaylistTarget::New { name: Some(name) })
        }
    };
    let submit = move |()| {
        let draft = state.playlist_draft.get_untracked();
        let (Some(target), Some(draft)) = (untrack(target), draft) else {
            return;
        };
        loading.set(true);
        let source = draft.into_source(count.get_untracked());
        state.fill_playlist(target, source, move || {
            loading.try_set(false);
        });
    };
    let cover = move |id: Option<String>| {
        let playlists = state.playlists.read_untracked();
        let mut playlists = playlists.iter().flatten();
        let images = playlists
            .find(|playlist| Some(&playlist.id) == id.as_ref())
            .map(|playlist| playlist.images.clone())
            .unwrap_or_default();
        view! { <IdealImage class="playlist-dialog-playlist-cover" images=images size=50 /> }
            .into_any()
    };

    let tab = move |label: &'static str, shows_existing: bool| {
        view! {
            <button
                type="button"
                class="tab"
                role="tab"
                aria-selected=move || (existing.get() == shows_existing).to_string()
                on:click=move |_| existing.set(shows_existing)
            >
                {label}
            </button>
        }
    };
    view! {
        <div class="text text-normal playlist-dialog-text">
            "Either select a playlist to add the songs to, or create a new one."
        </div>
        <div class="tabs playlist-dialog-tabs" role="tablist">
            {tab("Create", false)}
            {tab("Add to existing", true)}
        </div>
        <Show
            when=move || existing.get()
            fallback=move || {
                view! {
                    <span class="input input-wide">
                        <input
                            type="text"
                            aria-label="Name of the playlist"
                            placeholder="Name of the playlist..."
                            maxlength="100"
                            prop:value=name
                            on:input:target=move |event| name.set(event.target().value())
                        />
                    </span>
                }
            }
        >
            <Select
                label="Select a playlist"
                outlined=true
                class="input-wide"
                value=playlist_id
                options=Signal::derive(move || {
                    let playlists = state.playlists.get().unwrap_or_default();
                    playlists
                        .into_iter()
                        .map(|playlist| (Some(playlist.id), playlist.name))
                        .collect::<Vec<_>>()
                })
                on_change=move |id| playlist_id.set(id)
                picture=cover
            />
        </Show>
        {proposed.is_some().then(|| view! { <CountChooser count=count /> })}
        <div class="playlist-dialog-button">
            <LoadingButton
                loading=loading
                disabled=Signal::derive(move || target().is_none())
                on_click=submit
            >
                {move || if existing.get() { "Add" } else { "Create" }}
            </LoadingButton>
        </div>
    }
}

#[component]
fn CountChooser(count: RwSignal<i64>) -> impl IntoView {
    let custom = RwSignal::new(false);
    let options: Vec<_> = COUNTS
        .map(|count| (Some(count), count.to_string()))
        .into_iter()
        .chain([(None, "Custom".to_owned())])
        .collect();
    let choose = move |chosen: Option<i64>| {
        custom.set(chosen.is_none());
        if let Some(chosen) = chosen {
            count.set(chosen);
        }
    };
    view! {
        <Select
            label="Number of items"
            outlined=true
            class="input-wide count-chooser-number-select"
            value=Signal::derive(move || (!custom.get()).then(|| count.get()))
            options=options
            on_change=choose
        />
        <Show when=move || custom.get()>
            <span class="input input-wide count-chooser-input">
                <input
                    type="number"
                    min="1"
                    aria-label="Custom amount"
                    placeholder="Custom amount"
                    prop:value=move || count.get().to_string()
                    on:change:target=move |event| {
                        if let Ok(new) = event.target().value().parse::<i64>() {
                            count.set(new.max(1));
                        }
                        count.notify();
                    }
                />
            </span>
        </Show>
    }
}

/// Starts a playlist from what a page shows. Not for guests.
#[component]
pub fn CreatePlaylistButton(#[prop(into)] draft: Callback<(), PlaylistDraft>) -> impl IntoView {
    let state = state();
    (!state.is_guest_untracked()).then(|| {
        view! {
            <button
                type="button"
                class="button"
                on:click=move |_| state.playlist_draft.set(Some(draft.run(())))
            >
                "Create playlist"
            </button>
        }
    })
}
