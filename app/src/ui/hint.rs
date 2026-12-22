//! Explanations that appear next to what the mouse points at.

use leptos::{html, prelude::*};

use super::icons::{Icon, IconSize, Svg};

/// Below the children, or above them at the end of the window.
#[component]
pub fn Hint(
    #[prop(optional, into)] text: Signal<String>,
    /// Instead of the text, for longer explanations
    #[prop(optional, into)]
    content: Option<ViewFn>,
    children: Children,
) -> impl IntoView {
    let anchor = NodeRef::<html::Span>::new();
    let style = RwSignal::new(None::<String>);
    let show = move || {
        let Some(anchor) = anchor.get_untracked() else {
            return;
        };
        let rect = anchor.get_bounding_client_rect();
        let size = |size: Result<_, _>| {
            size.ok()
                .and_then(|size: wasm_bindgen::JsValue| size.as_f64())
        };
        let width = size(window().inner_width()).unwrap_or(1000.0);
        let height = size(window().inner_height()).unwrap_or(1000.0);
        // Half of the greatest width, and a margin
        let x = (rect.left() + rect.width() / 2.0).clamp(158.0, (width - 158.0).max(158.0));
        let y = if rect.bottom() + 90.0 > height {
            format!("bottom: {}px; margin-bottom: 14px", height - rect.top())
        } else {
            format!("top: {}px", rect.bottom())
        };
        style.set(Some(format!("left: {x}px; {y}")));
    };
    let hide = move || style.set(None);
    let shown = move |style: String| match &content {
        Some(content) => {
            let content = content.run();
            view! { <span class="hint hint-wide" role="tooltip" style=style>{content}</span> }
                .into_any()
        }
        None => view! { <span class="hint" role="tooltip" style=style>{text}</span> }.into_any(),
    };
    view! {
        <span
            class="hint-anchor"
            node_ref=anchor
            on:mouseenter=move |_| show()
            on:mouseleave=move |_| hide()
            on:focusin=move |_| show()
            on:focusout=move |_| hide()
        >
            {children()}
            {move || style.get().map(&shown)}
        </span>
    }
    .into_any()
}

#[component]
pub fn InfoHint(text: &'static str) -> impl IntoView {
    view! {
        <Hint text=text>
            <span class="i-tooltip-icon hint-anchor" tabindex="0" aria-label=text>
                <Svg icon=Icon::Info size=IconSize::Small />
            </span>
        </Hint>
    }
}
