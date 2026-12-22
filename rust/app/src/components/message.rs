//! Shows the message of the moment for two seconds.

use std::time::Duration;

use leptos::prelude::*;

use crate::{
    state::{Level, state},
    ui::{Icon, IconSize, Svg},
};

const SHOWN_FOR: Duration = Duration::from_secs(2);

#[component]
pub fn Message() -> impl IntoView {
    let state = state();
    let node_ref = NodeRef::new();
    let hovered = StoredValue::new(false);
    let close = move || state.message.set(None);

    Effect::new(move |timer: Option<Option<TimeoutHandle>>| {
        if let Some(Some(timer)) = timer {
            timer.clear();
        }
        state.message.read().is_some().then(|| {
            set_timeout_with_handle(
                move || {
                    if !hovered.try_get_value().unwrap_or_default() {
                        close();
                    }
                },
                SHOWN_FOR,
            )
            .ok()
        })?
    });
    // As a popover it is above open dialogs, which are above everything else.
    Effect::new(move |_| {
        state.message.track();
        let Some(node) = node_ref.get() else {
            return;
        };
        let node: web_sys::HtmlDivElement = node;
        let _ = node.show_popover();
    });

    move || {
        state.message.get().map(|message| {
            let level = match message.level {
                Level::Info => "message-info",
                Level::Success => "message-success",
                Level::Error => "message-error",
            };
            view! {
                <div
                    class="snackbar"
                    popover="manual"
                    role="alert"
                    node_ref=node_ref
                    on:mouseenter=move |_| hovered.set_value(true)
                    on:mouseleave=move |_| {
                        hovered.set_value(false);
                        close();
                    }
                >
                    <div class=format!("message-alert {level}")>
                        <span class="text-on-dark text-normal">{message.text}</span>
                        <button
                            type="button"
                            class="icon-button icon-button-small"
                            aria-label="Close"
                            on:click=move |_| close()
                        >
                            <Svg icon=Icon::Close size=IconSize::Small class="message-icon" />
                        </button>
                    </div>
                </div>
            }
        })
    }
}
