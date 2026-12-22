//! Checkboxes and radio buttons.

use leptos::prelude::*;

use super::icons::{Icon, Svg};

#[component]
pub fn Checkbox(
    #[prop(into)] checked: Signal<bool>,
    #[prop(into)] on_change: Callback<bool>,
    #[prop(optional, into)] label: &'static str,
    #[prop(optional)] disabled: bool,
) -> impl IntoView {
    view! {
        <span class="choice checkbox">
            <input
                type="checkbox"
                disabled=disabled
                aria-label=(!label.is_empty()).then_some(label)
                prop:checked=checked
                checked=checked.get_untracked()
                on:change:target=move |event| on_change.run(event.target().checked())
            />
            <Svg icon=Icon::Unchecked />
            <Svg icon=Icon::Checked />
        </span>
    }
}

#[component]
pub fn RadioButton(
    /// Buttons with the same name belong together.
    name: &'static str,
    value: &'static str,
    #[prop(into)] checked: Signal<bool>,
    #[prop(into)] on_choose: Callback<()>,
) -> impl IntoView {
    view! {
        <label class="choice-label">
            <span class="choice">
                <input
                    type="radio"
                    name=name
                    value=value
                    prop:checked=checked
                    checked=checked.get_untracked()
                    on:change=move |_| on_choose.run(())
                />
                <Svg icon=Icon::RadioOff />
                <Svg icon=Icon::RadioOn />
            </span>
            <span class="text text-normal">{value}</span>
        </label>
    }
}
