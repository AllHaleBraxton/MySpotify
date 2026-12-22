//! Learns from the browser when an element changes its size or comes into view.

use leptos::{html, prelude::*};
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{Element, IntersectionObserver, IntersectionObserverEntry, ResizeObserver};

/// Stops when it is dropped.
enum Watch {
    Size(
        ResizeObserver,
        #[expect(unused, reason = "kept alive")] Closure<dyn FnMut()>,
    ),
    Sight(
        IntersectionObserver,
        #[expect(unused, reason = "kept alive")] Closure<dyn FnMut(js_sys::Array)>,
    ),
}

impl Drop for Watch {
    fn drop(&mut self) {
        match self {
            Self::Size(observer, _) => observer.disconnect(),
            Self::Sight(observer, _) => observer.disconnect(),
        }
    }
}

/// Width and height without borders, zero until they are known.
pub fn size_of(node: NodeRef<html::Div>) -> Signal<(f64, f64)> {
    let size = RwSignal::new((0.0, 0.0));
    Effect::new(move |_| {
        let element: Element = node.get()?.into();
        let measure = {
            let element = element.clone();
            move || {
                let new = (
                    element.client_width().into(),
                    element.client_height().into(),
                );
                if size.try_get_untracked().is_some_and(|size| size != new) {
                    size.set(new);
                }
            }
        };
        let closure = Closure::<dyn FnMut()>::new(measure);
        let observer = ResizeObserver::new(closure.as_ref().unchecked_ref()).ok()?;
        observer.observe(&element);
        Some(Watch::Size(observer, closure))
    });
    size.into()
}

/// Whether the element is on the screen, or at most 400 pixels away from it.
pub fn is_near(node: NodeRef<html::Div>) -> Signal<bool> {
    let near = RwSignal::new(false);
    Effect::new(move |_| {
        let element: Element = node.get()?.into();
        let look = move |entries: js_sys::Array| {
            let last = entries.pop().dyn_into::<IntersectionObserverEntry>();
            if let Ok(last) = last {
                near.try_set(last.is_intersecting());
            }
        };
        let closure = Closure::<dyn FnMut(js_sys::Array)>::new(look);
        let options = web_sys::IntersectionObserverInit::new();
        options.set_root_margin("400px");
        let observer =
            IntersectionObserver::new_with_options(closure.as_ref().unchecked_ref(), &options)
                .ok()?;
        observer.observe(&element);
        Some(Watch::Sight(observer, closure))
    });
    near.into()
}
