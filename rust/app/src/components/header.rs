//! The top of a page: its title, and the interval that its numbers are about.

use leptos::prelude::*;

use super::interval_selector::IntervalSelector;
use crate::{
    state::state,
    ui::{Icon, Svg},
};

#[component]
pub fn Header<T, S>(
    title: T,
    /// Instead of the title in narrow windows.
    #[prop(optional)]
    tiny_title: Option<&'static str>,
    subtitle: S,
    #[prop(optional)] left: Option<AnyView>,
    #[prop(optional)] right: Option<AnyView>,
    #[prop(optional)] hide_interval: bool,
) -> impl IntoView
where
    T: IntoView,
    S: IntoView,
{
    let state = state();
    view! {
        <div class="header">
            <div class="header-left">
                <button
                    type="button"
                    class="icon-button header-drawerbutton"
                    aria-label="Open the menu"
                    on:click=move |_| state.drawer_open.set(true)
                >
                    <Svg icon=Icon::Menu />
                </button>
                {left}
                <div class="header-texts">
                    <h1 class="text text-title">
                        <span class:header-wide=tiny_title.is_some()>{title}</span>
                        {tiny_title.map(|title| view! { <span class="header-tiny">{title}</span> })}
                    </h1>
                    <span class="text text-normal header-wide">{subtitle}</span>
                </div>
            </div>
            {right}
            {(!hide_interval)
                .then(|| {
                    view! {
                        <div>
                            <IntervalSelector value=state.interval on_change=state.interval />
                        </div>
                    }
                })}
        </div>
    }
    .into_any()
}
