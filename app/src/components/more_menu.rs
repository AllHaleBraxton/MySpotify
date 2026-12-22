use leptos::prelude::*;

use crate::ui::{Align, Icon, IconSize, Place, Popover, Svg};

/// A button with three points that opens a menu.
#[component]
pub fn MoreMenu(children: ChildrenFn) -> impl IntoView {
    let at = RwSignal::new(None::<Place>);
    let children = StoredValue::new(children);
    view! {
        <button
            type="button"
            class="icon-button icon-button-small"
            aria-label="More"
            aria-haspopup="menu"
            on:click=move |event| at.set(Place::left_of_target(&event))
        >
            <Svg icon=Icon::MoreVertical size=IconSize::Small />
        </button>
        <Popover at=at align=Align::End>
            // A click on any entry closes the menu.
            <div class="three-points-popper" on:click=move |_| at.set(None)>
                {children.with_value(|children| children())}
            </div>
        </Popover>
    }
}
