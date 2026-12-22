use leptos::prelude::*;
use shared::catalog::Image;

use crate::{
    state::state,
    ui::{Icon, IdealImage, Svg},
};

/// A cover. When the mouse is over a parent with the class `play-button-holder`,
/// it turns into a button that plays the track on Spotify.
#[component]
pub fn PlayButton(
    #[prop(into)] track_id: String,
    covers: Vec<Image>,
    #[prop(optional)] class: &'static str,
) -> impl IntoView {
    let state = state();
    view! {
        <div class=format!("play-cover {class}")>
            <IdealImage images=covers size=48 class="play-image play-cover-image" />
            <button
                type="button"
                class="icon-button play-button"
                aria-label="Play on Spotify"
                on:click=move |event| {
                    event.stop_propagation();
                    state.play(track_id.clone());
                }
            >
                <Svg icon=Icon::Play class="play-cover-icon" />
            </button>
        </div>
    }
}
