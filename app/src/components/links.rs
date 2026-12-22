//! Names that lead to their page.

use leptos::prelude::*;
use shared::{catalog::Artist, stats::ItemKind};

pub fn path_to(kind: ItemKind, id: &str) -> String {
    let page = match kind {
        ItemKind::Track => "song",
        ItemKind::Album => "album",
        ItemKind::Artist => "artist",
    };
    format!("/{page}/{id}")
}

#[component]
pub fn ItemLink(
    kind: ItemKind,
    #[prop(into)] id: String,
    #[prop(into)] name: String,
    /// Normal text by default
    #[prop(default = "text text-normal")]
    class: &'static str,
) -> impl IntoView {
    let title = name.clone();
    view! {
        <span class=class title=title>
            <a class="inline-link" href=path_to(kind, &id)>
                {name}
            </a>
        </span>
    }
}

/// All artists, with commas in between.
#[component]
pub fn ArtistLinks(
    artists: Vec<Artist>,
    #[prop(default = "text-normal")] class: &'static str,
) -> impl IntoView {
    artists
        .into_iter()
        .enumerate()
        .map(|(index, artist)| {
            view! {
                {(index > 0).then_some(", ")}
                <ItemLink kind=ItemKind::Artist id=artist.id name=artist.name class=class />
            }
        })
        .collect_view()
}
