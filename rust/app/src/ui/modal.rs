//! Windows above the page. They are `<dialog>` elements, so the browser keeps
//! the focus inside, closes them with Escape and puts them above the page.

use leptos::{ev::MouseEvent, html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{HtmlDialogElement, HtmlElement};

/// The children exist only while it is open.
#[component]
pub fn Modal(
    #[prop(into)] open: Signal<bool>,
    #[prop(into)] on_close: Callback<()>,
    class: &'static str,
    #[prop(optional, into)] label: Signal<Option<String>>,
    #[prop(optional)] node_ref: NodeRef<html::Dialog>,
    children: ChildrenFn,
) -> impl IntoView {
    Effect::new(move |_| {
        let open = open.get();
        let Some(dialog): Option<HtmlDialogElement> = node_ref.get() else {
            return;
        };
        if !open {
            dialog.close();
        } else if !dialog.open() && dialog.show_modal().is_ok() {
            // Once the children are there
            request_animation_frame(move || {
                if let Ok(Some(first)) = dialog.query_selector("[autofocus]")
                    && let Some(first) = first.dyn_ref::<HtmlElement>()
                {
                    let _ = first.focus();
                }
            });
        }
    });

    let outside = move |event: &MouseEvent| {
        node_ref
            .get_untracked()
            .is_some_and(|dialog: HtmlDialogElement| {
                let rect = dialog.get_bounding_client_rect();
                let (x, y) = (f64::from(event.client_x()), f64::from(event.client_y()));
                // A click made with the keyboard has no position.
                let has_position = event.detail() > 0;
                let inside = (rect.left()..=rect.right()).contains(&x)
                    && (rect.top()..=rect.bottom()).contains(&y);
                has_position && !inside
            })
    };
    // Dragging out of a text field is not a click outside.
    let pressed_outside = StoredValue::new(false);
    let children = StoredValue::new(children);
    view! {
        <dialog
            class=format!("modal {class}")
            node_ref=node_ref
            aria-label=label
            // Not on the first button, which would look chosen.
            autofocus
            tabindex="-1"
            on:cancel=move |event: web_sys::Event| {
                event.prevent_default();
                on_close.run(());
            }
            on:mousedown=move |event| {
                event.stop_propagation();
                pressed_outside.set_value(outside(&event));
            }
            // What is below must not react as well.
            on:contextmenu=|event| event.stop_propagation()
            on:touchstart=|event| event.stop_propagation()
            on:click=move |event| {
                event.stop_propagation();
                if pressed_outside.get_value() && outside(&event) {
                    on_close.run(());
                }
            }
        >
            <Show when=move || open.get()>{children.with_value(|children| children())}</Show>
        </dialog>
    }
    .into_any()
}

/// A window with a title in the middle of the page.
#[component]
pub fn Dialog(
    #[prop(into)] open: Signal<bool>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] title: Signal<String>,
    /// 600 px, or as much as there is.
    #[prop(optional)]
    wide: bool,
    children: ChildrenFn,
) -> impl IntoView {
    let children = StoredValue::new(children);
    view! {
        <Modal
            open=open
            on_close=on_close
            class=if wide { "dialog dialog-wide" } else { "dialog" }
            label=Signal::derive(move || Some(title.get()))
        >
            <h2 class="dialog-title">{title}</h2>
            <div class="dialog-content">{children.with_value(|children| children())}</div>
        </Modal>
    }
    .into_any()
}

/// What a popover is next to, in pixels of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub left: f64,
    pub top: f64,
    pub width: f64,
}

impl Place {
    pub fn below(element: &web_sys::Element) -> Self {
        let rect = element.get_bounding_client_rect();
        Self {
            left: rect.left(),
            top: rect.bottom(),
            width: rect.width(),
        }
    }

    /// Below the button that was clicked.
    pub fn below_target(event: &MouseEvent) -> Option<Self> {
        let target = event.current_target()?;
        target.dyn_ref::<web_sys::Element>().map(Self::below)
    }

    /// Ends where the button that was clicked begins.
    pub fn left_of_target(event: &MouseEvent) -> Option<Self> {
        let target = event.current_target()?;
        let rect = target
            .dyn_ref::<web_sys::Element>()?
            .get_bounding_client_rect();
        Some(Self {
            left: rect.left(),
            top: rect.top(),
            width: 0.0,
        })
    }

    pub fn at_pointer(event: &MouseEvent) -> Self {
        Self {
            left: event.client_x().into(),
            top: event.client_y().into(),
            width: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

/// Distance to the edges of the window.
const MARGIN: f64 = 16.0;

/// A menu. It is open while it has a place.
#[component]
pub fn Popover(
    at: RwSignal<Option<Place>>,
    #[prop(optional)] align: Align,
    children: ChildrenFn,
) -> impl IntoView {
    let node_ref = NodeRef::<html::Dialog>::new();
    let children = StoredValue::new(children);
    Effect::new(move |_| {
        let (Some(place), Some(dialog)) = (at.get(), node_ref.get()) else {
            return;
        };
        let set = move |dialog: &HtmlDialogElement| {
            let page = document().document_element();
            let (width, height) =
                page.map_or((0, 0), |page| (page.client_width(), page.client_height()));
            let rect = dialog.get_bounding_client_rect();
            let left = match align {
                Align::Start => place.left,
                Align::Center => place.left + (place.width - rect.width()) / 2.0,
                Align::End => place.left + place.width - rect.width(),
            };
            let fit = |position: f64, size: f64, window: i32| {
                position.min(f64::from(window) - MARGIN - size).max(MARGIN)
            };
            let style = format!(
                "left: {}px; top: {}px; min-width: {}px",
                fit(left, rect.width(), width),
                fit(place.top, rect.height(), height),
                place.width,
            );
            let _ = dialog.set_attribute("style", &style);
        };
        set(&dialog);
        // Its size is known when the children are there.
        request_animation_frame(move || set(&dialog));
    });
    view! {
        <Modal
            open=Signal::derive(move || at.get().is_some())
            on_close=move |()| at.set(None)
            class="popover"
            node_ref=node_ref
        >
            {children.with_value(|children| children())}
        </Modal>
    }
    .into_any()
}
