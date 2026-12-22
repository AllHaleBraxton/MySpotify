//! Finds tracks, artists and albums by name.

use leptos::{ev::KeyboardEvent, html, prelude::*};
use shared::{
    catalog::{Artist, Image},
    stats::ItemKind,
};
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

use crate::{
    api::catalog,
    state::state,
    ui::{Icon, IconSize, IdealImage, Modal, Spinner, Svg, fetched_unless},
};

/// Shorter texts match too much.
const MIN_LENGTH: usize = 3;

fn name_of(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Track => "track",
        ItemKind::Artist => "artist",
        ItemKind::Album => "album",
    }
}

fn title_of(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Track => "Tracks",
        ItemKind::Artist => "Artists",
        ItemKind::Album => "Albums",
    }
}

#[derive(Clone)]
struct Found {
    kind: ItemKind,
    id: String,
    name: String,
    artists: Option<String>,
    images: Vec<Image>,
}

fn names(artists: &[Artist]) -> Option<String> {
    let names: Vec<_> = artists.iter().map(|artist| artist.name.as_str()).collect();
    Some(names.join(", "))
}

#[component]
pub fn Search(
    open: RwSignal<bool>,
    kinds: &'static [ItemKind],
    /// Gets the kind, id and name.
    on_pick: Callback<(ItemKind, String, String)>,
) -> impl IntoView {
    let state = state();
    let text = RwSignal::new(String::new());
    let results = fetched_unless(
        move || {
            let text = text.read().trim().to_owned();
            (text.chars().count() >= MIN_LENGTH).then(|| (state.token(), text))
        },
        |(token, text)| catalog::search(token, text),
    );
    let found = Memo::new(move |_| {
        let Some(results) = results.ok() else {
            return Found::none();
        };
        let tracks = results.tracks.into_iter().map(|found| Found {
            kind: ItemKind::Track,
            id: found.track.id,
            name: found.track.name,
            artists: names(&found.artists),
            images: found.album.map(|album| album.images).unwrap_or_default(),
        });
        let artists = results.artists.into_iter().map(|artist| Found {
            kind: ItemKind::Artist,
            id: artist.id,
            name: artist.name,
            artists: None,
            images: artist.images,
        });
        let albums = results.albums.into_iter().map(|found| Found {
            kind: ItemKind::Album,
            id: found.album.id,
            name: found.album.name,
            artists: names(&found.artists),
            images: found.album.images,
        });
        let all = tracks.chain(artists).chain(albums);
        all.filter(|found| kinds.contains(&found.kind)).collect()
    });
    let pick = move |kind, id, name| {
        text.set(String::new());
        open.set(false);
        on_pick.run((kind, id, name));
    };

    let section = move |kind: ItemKind| {
        let found = found.get();
        let found: Vec<_> = found
            .into_iter()
            .filter(|found| found.kind == kind)
            .collect();
        (!found.is_empty()).then(|| {
            view! {
                <div class="section-section">
                    <span class="section-sticky text-big text-greyed">{title_of(kind)}</span>
                    <div class="section-results">
                        {found
                            .into_iter()
                            .map(|Found { id, name, artists, images, .. }| {
                                let picked = name.clone();
                                view! {
                                    <button
                                        type="button"
                                        class="no-button section-result"
                                        on:click=move |_| pick(kind, id.clone(), picked.clone())
                                    >
                                        <IdealImage class="section-cover" images=images size=48 />
                                        <span class="section-texts">
                                            <span class="text text-big section-name">{name}</span>
                                            {artists
                                                .map(|artists| {
                                                    view! {
                                                        <span class="text-normal section-subtitle">
                                                            {artists}
                                                        </span>
                                                    }
                                                })}
                                        </span>
                                    </button>
                                }
                            })
                            .collect_view()}
                    </div>
                </div>
            }
        })
    };

    let content = NodeRef::<html::Div>::new();
    let input = NodeRef::<html::Input>::new();
    let kind_names: Vec<_> = kinds.iter().map(|kind| name_of(*kind)).collect();
    let placeholder = format!("Search for an {}...", kind_names.join(", "));
    view! {
        <Modal open=open on_close=move |()| open.set(false) class="search-paper" label=placeholder.clone()>
            <div on:keydown=move |event| move_focus(&event, input, content)>
                <div class="search-paper-searchwrapper">
                    <Svg icon=Icon::Search size=IconSize::Large />
                    <input
                        node_ref=input
                        autofocus
                        type="text"
                        class="search-paper-search"
                        placeholder=placeholder.clone()
                        aria-label=placeholder.clone()
                        maxlength="64"
                        prop:value=text
                        on:input:target=move |event| text.set(event.target().value())
                    />
                    <Show
                        when=move || results.loading.get()
                        fallback=move || {
                            view! {
                                <span class="search-paper-resultcount text-big text-greyed">
                                    {move || found.read().len()} " results"
                                </span>
                            }
                        }
                    >
                        <Spinner size=20 />
                    </Show>
                </div>
                <div class="search-paper-content" node_ref=content>
                    <div class="search-paper-innercontent">
                        {move || {
                            [ItemKind::Track, ItemKind::Artist, ItemKind::Album]
                                .map(section)
                                .collect_view()
                        }}
                    </div>
                </div>
            </div>
        </Modal>
    }
}

impl Found {
    fn none() -> Vec<Self> {
        Vec::new()
    }
}

impl PartialEq for Found {
    fn eq(&self, other: &Self) -> bool {
        (self.kind, &self.id) == (other.kind, &other.id)
    }
}

/// The arrow keys go through the results, and from the first back to the text.
fn move_focus(event: &KeyboardEvent, input: NodeRef<html::Input>, content: NodeRef<html::Div>) {
    let down = match event.key().as_str() {
        "ArrowDown" => true,
        "ArrowUp" => false,
        _ => return,
    };
    let (Some(input), Some(content)) = (input.get_untracked(), content.get_untracked()) else {
        return;
    };
    event.prevent_default();
    let Ok(results) = content.query_selector_all("button") else {
        return;
    };
    let focused = document().active_element();
    let current = (0..results.length()).find(|index| {
        let result = results.item(*index);
        result.as_ref() == focused.as_ref().map(AsRef::as_ref)
    });
    let next = match (current, down) {
        (None, true) => results.item(0),
        (Some(current), true) => results.item(current + 1),
        (None | Some(0), false) => {
            let _ = input.focus();
            None
        }
        (Some(current), false) => results.item(current - 1),
    };
    if let Some(next) = next.as_ref().and_then(|next| next.dyn_ref::<HtmlElement>()) {
        let _ = next.focus();
    }
}
