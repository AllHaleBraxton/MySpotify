//! What is shown while something is on its way.

use leptos::prelude::*;

#[component]
pub fn Spinner(#[prop(default = 40)] size: i32) -> impl IntoView {
    view! {
        <svg
            class="spinner"
            viewBox="22 22 44 44"
            width=size
            height=size
            role="progressbar"
            aria-label="Loading"
        >
            <circle cx="44" cy="44" r="20.2"></circle>
        </svg>
    }
}

/// A spinner with its own line, for lists and charts.
#[component]
pub fn SpinnerBlock(#[prop(optional)] text: &'static str) -> impl IntoView {
    view! {
        <div class="loader">
            <Spinner size=24 />
            {(!text.is_empty())
                .then(|| view! { <div class="loader-text text text-normal">{text}</div> })}
        </div>
    }
}

/// A box in place of an image or chart. Sizes are in CSS units.
#[component]
pub fn Skeleton(
    #[prop(optional, into)] width: Option<String>,
    #[prop(optional, into)] height: Option<String>,
    #[prop(optional)] class: &'static str,
) -> impl IntoView {
    view! { <span class=format!("skeleton {class}") style:width=width style:height=height></span> }
}

/// A box in place of a line of text, as high as the text would be.
#[component]
pub fn TextSkeleton(
    #[prop(optional, into)] width: Option<String>,
    #[prop(optional)] class: &'static str,
) -> impl IntoView {
    view! { <span class=format!("skeleton skeleton-text {class}") style:width=width></span> }
}

/// Cannot be pressed again until the work is done.
#[component]
pub fn LoadingButton(
    #[prop(into)] loading: Signal<bool>,
    #[prop(optional, into)] disabled: Signal<bool>,
    #[prop(into)] on_click: Callback<()>,
    children: Children,
) -> impl IntoView {
    view! {
        <button
            type="button"
            class="button button-contained"
            disabled=move || loading.get() || disabled.get()
            on:click=move |_| on_click.run(())
        >
            <span class="loading-button">
                <Show when=move || loading.get()>
                    <span class="loading-button-loading">
                        <Spinner size=16 />
                    </span>
                </Show>
                <span>{children()}</span>
            </span>
        </button>
    }
}
