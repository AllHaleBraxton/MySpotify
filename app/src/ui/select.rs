//! A choice from a list that opens on demand.

use leptos::{ev::KeyboardEvent, html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

use super::{
    icons::{Icon, Svg},
    modal::{Align, Place, Popover},
};

#[component]
pub fn Select<T>(
    #[prop(into)] value: Signal<T>,
    #[prop(into)] options: Signal<Vec<(T, String)>>,
    #[prop(into)] on_change: Callback<T>,
    /// Read out, and shown in the frame of outlined ones.
    label: &'static str,
    /// Drawn before the name of an option.
    #[prop(optional, into)]
    picture: Option<Callback<T, AnyView>>,
    #[prop(optional)] outlined: bool,
    #[prop(optional)] class: &'static str,
) -> impl IntoView
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let at = RwSignal::new(None::<Place>);
    let button = NodeRef::<html::Button>::new();
    let chosen = move || {
        let value = value.get();
        let options = options.get();
        let found = options.into_iter().find(|(option, _)| *option == value);
        found.map(|(_, name)| name).unwrap_or_default()
    };
    let open = move || at.set(button.get_untracked().map(|button| Place::below(&button)));
    let outline = if outlined { "select-outlined" } else { "" };
    view! {
        <span class=format!("input select {outline} {class}")>
            {outlined.then(|| view! { <span class="select-label">{label}</span> })}
            <button
                type="button"
                node_ref=button
                aria-label=move || format!("{label}: {}", chosen())
                aria-haspopup="listbox"
                aria-expanded=move || at.get().is_some().to_string()
                on:click=move |_| open()
                on:keydown=move |event| {
                    if matches!(event.key().as_str(), "ArrowDown" | "ArrowUp") {
                        event.prevent_default();
                        open();
                    }
                }
            >
                {chosen}
            </button>
            <Svg icon=Icon::Dropdown />
            <Popover at=at align=Align::Center>
                <div class="options" role="listbox" aria-label=label on:keydown=move_focus>
                    {move || {
                        options
                            .get()
                            .into_iter()
                            .map(|(option, name)| {
                                let selected = value.get_untracked() == option;
                                let picture = picture.map(|picture| picture.run(option.clone()));
                                view! {
                                    <button
                                        type="button"
                                        class="option"
                                        role="option"
                                        autofocus=selected
                                        aria-selected=selected.to_string()
                                        on:click=move |_| {
                                            at.set(None);
                                            on_change.run(option.clone());
                                        }
                                    >
                                        {picture} {name}
                                    </button>
                                }
                            })
                            .collect_view()
                    }}
                </div>
            </Popover>
        </span>
    }
    .into_any()
}

/// The arrow keys go through the options.
fn move_focus(event: KeyboardEvent) {
    let Some(focused) = document().active_element() else {
        return;
    };
    let next = match event.key().as_str() {
        "ArrowDown" => focused.next_element_sibling(),
        "ArrowUp" => focused.previous_element_sibling(),
        _ => return,
    };
    event.prevent_default();
    if let Some(next) = next.as_ref().and_then(|next| next.dyn_ref::<HtmlElement>()) {
        let _ = next.focus();
    }
}
