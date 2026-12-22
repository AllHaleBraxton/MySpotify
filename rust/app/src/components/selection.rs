//! Choosing several tracks of a list with the mouse, as in a file manager.

use leptos::{
    ev::{MouseEvent, PointerEvent},
    prelude::*,
};
use wasm_bindgen::JsCast;
use web_sys::Element;

use crate::{
    state::{PlaylistDraft, is_mac, state},
    ui::{Place, Popover},
};

/// Positions in a list, in the order in which they were chosen.
#[derive(Clone, Copy)]
pub struct Selection {
    chosen: RwSignal<Vec<usize>>,
    menu_at: RwSignal<Option<Place>>,
}

impl Selection {
    pub fn new() -> Self {
        Self {
            chosen: RwSignal::new(Vec::new()),
            menu_at: RwSignal::new(None),
        }
    }

    pub fn clear(self) {
        self.chosen.set(Vec::new());
    }

    fn click(self, index: usize, event: &MouseEvent) {
        let add = if is_mac() {
            event.meta_key()
        } else {
            event.ctrl_key()
        };
        self.chosen.update(|chosen| {
            if event.shift_key() {
                extend(chosen, index);
            } else if !add {
                *chosen = vec![index];
            } else if !chosen.contains(&index) {
                chosen.push(index);
            }
        });
    }

    fn open_menu(self, index: usize, event: &MouseEvent) {
        if !self.chosen.read_untracked().contains(&index) {
            self.chosen.set(vec![index]);
        }
        self.menu_at.set(Some(Place::at_pointer(event)));
    }
}

/// Everything from the last chosen one to `index`.
fn extend(chosen: &mut Vec<usize>, index: usize) {
    let last = chosen.last().copied().unwrap_or(index);
    let new: Vec<_> = if last <= index {
        (last..=index).collect()
    } else {
        (index..=last).rev().collect()
    };
    let new: Vec<_> = new
        .into_iter()
        .filter(|new| !chosen.contains(new))
        .collect();
    chosen.extend(new);
}

#[component]
pub fn Selectable(selection: Selection, index: usize, children: Children) -> impl IntoView {
    let selected = Memo::new(move |_| selection.chosen.read().contains(&index));
    // Fingers scroll and open the menu of a track instead.
    let is_mouse = StoredValue::new(true);
    let click = move |event: MouseEvent| {
        let on_control = event
            .target()
            .and_then(|target| target.dyn_into::<Element>().ok())
            .and_then(|target| target.closest("a, button").ok().flatten())
            .is_some();
        if is_mouse.get_value() && !on_control {
            selection.click(index, &event);
        }
    };
    let menu = move |event: MouseEvent| {
        event.prevent_default();
        if is_mouse.get_value() {
            selection.open_menu(index, &event);
        }
    };
    view! {
        <div
            class="selectable"
            class:selectable-selected=selected
            on:pointerdown=move |event: PointerEvent| {
                is_mouse.set_value(event.pointer_type() == "mouse");
            }
            on:click=click
            on:contextmenu=menu
        >
            {children()}
        </div>
    }
}

/// Opens with the right mouse button.
#[component]
pub fn SelectionMenu(
    selection: Selection,
    /// Gives the id of the track at a position.
    #[prop(into)]
    track_id: Callback<usize, Option<String>>,
) -> impl IntoView {
    let state = state();
    let add = move |_| {
        let chosen = selection.chosen.get_untracked();
        let ids = chosen.into_iter().filter_map(|index| track_id.run(index));
        selection.menu_at.set(None);
        state
            .playlist_draft
            .set(Some(PlaylistDraft::Tracks(ids.collect())));
    };
    view! {
        <Popover at=selection.menu_at>
            <strong class="menu-title">{selection.chosen.read().len()} " songs selected"</strong>
            <button
                type="button"
                class="menu-item"
                disabled=move || state.is_guest()
                on:click=add
            >
                "Add to playlist"
            </button>
        </Popover>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_extends_in_both_directions() {
        let mut chosen = vec![3];
        extend(&mut chosen, 5);
        assert_eq!(chosen, [3, 4, 5]);
        extend(&mut chosen, 2);
        assert_eq!(chosen, [3, 4, 5, 2]);
        let mut chosen = Vec::new();
        extend(&mut chosen, 7);
        assert_eq!(chosen, [7]);
    }
}
