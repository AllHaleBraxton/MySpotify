use leptos::prelude::*;

/// An image, and next to it a name above an explanation.
#[component]
pub fn TwoLines<I, F, S>(
    image: I,
    first: F,
    second: S,
    #[prop(optional)] class: &'static str,
) -> impl IntoView
where
    I: IntoView,
    F: IntoView,
    S: IntoView,
{
    view! {
        <div class=format!("image-two-lines {class}")>
            {image} <div class="image-two-lines-content">
                <strong class="text text-normal image-two-lines-first">{first}</strong>
                <span class="text text-normal">{second}</span>
            </div>
        </div>
    }
    .into_any()
}

/// In the middle of the window.
#[component]
pub fn FullscreenCentered(children: Children) -> impl IntoView {
    view! { <div class="fullscreen-centered">{children()}</div> }
}
