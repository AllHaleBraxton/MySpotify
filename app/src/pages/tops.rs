//! What someone listened to most in the chosen interval.

use leptos::prelude::*;
use shared::stats::{ItemKind, TopItem};

use crate::{
    api::tops,
    components::{
        Card, CreatePlaylistButton, DEFAULT_COUNT, Endless, EndlessRows, Header, ItemLink, Names,
        Selectable, Selection, SelectionMenu, TopTrackHeader, TopTrackRow, totals,
    },
    state::{PlaylistDraft, state},
    ui::IdealImage,
};

fn top(kind: ItemKind) -> Endless<TopItem> {
    let state = state();
    let interval = state.resolved_interval();
    Endless::new(
        move || (state.token(), interval.get().interval),
        move |(token, interval), offset, limit| tops::top(token, interval, kind, offset, limit),
    )
}

#[component]
pub fn TopSongs() -> impl IntoView {
    let interval = state().resolved_interval();
    let songs = top(ItemKind::Track);
    let selection = Selection::new();
    Effect::new(move |_| {
        songs.list().track();
        selection.clear();
    });
    let track_id = move |index: usize| {
        let items = songs.items.read_untracked();
        items.get(index).map(|(_, item)| item.track.id.clone())
    };
    let draft = move |()| PlaylistDraft::Top {
        interval: interval.get_untracked().interval,
        count: DEFAULT_COUNT,
    };
    let create = view! { <CreatePlaylistButton draft=draft /> };
    view! {
        <Header title="Top songs" subtitle="Here are the songs you listened to the most" />
        <div class="tops-content">
            <Card title="Top songs" no_border=true right=create.into_any()>
                <EndlessRows
                    of=songs
                    header=view! { <TopTrackHeader /> }.into_any()
                    row=move |(index, item)| {
                        view! {
                            <Selectable selection=selection index=index>
                                <TopTrackRow index=index item=item />
                            </Selectable>
                        }
                            .into_any()
                    }
                />
            </Card>
        </div>
        <SelectionMenu selection=selection track_id=track_id />
    }
}

#[component]
pub fn TopAlbums() -> impl IntoView {
    let header = view! {
        <div class="grid-rowwrapper grid-albums grid-headline row-header">
            <div></div>
            <span class="text text-normal">"Album name"</span>
            <span class="text text-normal">"Count"</span>
            <span class="text text-normal center medium">"Total"</span>
        </div>
    };
    let row = |(index, item): (usize, TopItem)| {
        let totals = totals(&item);
        view! {
            <div class="grid-rowwrapper grid-albums">
                <strong class="text text-normal">"#" {index + 1}</strong>
                <IdealImage class="row-cover" images=item.album.images size=48 />
                <Names
                    kind=ItemKind::Album
                    id=item.album.id
                    name=item.album.name
                    artists=vec![item.artist]
                />
                {totals}
            </div>
        }
        .into_any()
    };
    view! {
        <Header title="Top albums" subtitle="Here are the albums you listened to the most" />
        <div class="tops-content">
            <Card title="Top albums" no_border=true>
                <EndlessRows of=top(ItemKind::Album) header=header.into_any() row=row />
            </Card>
        </div>
    }
}

#[component]
pub fn TopArtists() -> impl IntoView {
    let header = view! {
        <div class="grid-rowwrapper grid-artists grid-headline row-header">
            <div></div>
            <span class="text text-normal">"Artist name"</span>
            <span class="text text-normal wide">"Genres"</span>
            <span class="text text-normal">"Count"</span>
            <span class="text text-normal center medium">"Total"</span>
        </div>
    };
    let row = |(index, item): (usize, TopItem)| {
        let totals = totals(&item);
        let genres = item.artist.genres.join(", ");
        let title = genres.clone();
        view! {
            <div class="grid-rowwrapper grid-artists row">
                <strong class="text text-normal">"#" {index + 1}</strong>
                <IdealImage class="row-cover" images=item.artist.images size=48 />
                <div class="otext">
                    <ItemLink kind=ItemKind::Artist id=item.artist.id name=item.artist.name />
                </div>
                <span class="text text-normal otext wide" title=title>
                    {genres}
                </span>
                {totals}
            </div>
        }
        .into_any()
    };
    view! {
        <Header title="Top artists" subtitle="Here are the artists you listened to the most" />
        <div class="tops-content">
            <Card title="Top artists" no_border=true>
                <EndlessRows of=top(ItemKind::Artist) header=header.into_any() row=row />
            </Card>
        </div>
    }
}
