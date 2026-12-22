use leptos::prelude::*;

use crate::{state::state, ui::Modal};

/// Asks before an artist disappears from all statistics, or comes back.
#[component]
pub fn BlacklistDialog(
    open: RwSignal<bool>,
    #[prop(into)] artist_id: String,
    #[prop(into)] artist_name: String,
) -> impl IntoView {
    let state = state();
    let id = StoredValue::new(artist_id);
    // It must not change while it closes.
    let hidden = Memo::new(move |hidden: Option<&bool>| match (open.get(), hidden) {
        (false, Some(hidden)) => *hidden,
        _ => id.with_value(|id| state.is_blacklisted(id)),
    });
    let verb = move || {
        if hidden.get() {
            "unblacklist"
        } else {
            "blacklist"
        }
    };
    let title = {
        let name = artist_name.clone();
        Signal::derive(move || Some(format!("Do you really want to {} {name}", verb())))
    };
    let answer = move |_| {
        if hidden.get_untracked() {
            state.unblacklist_artist(id.get_value());
        } else {
            state.blacklist_artist(id.get_value());
        }
        open.set(false);
    };
    view! {
        <Modal class="dialog" label=title open=open on_close=move |()| open.set(false)>
            <div class="dialog-content dialog-untitled">
            <span class="text text-normal">
                {move || {
                    if hidden.get() {
                        "Unblacklisting will result in having the artist back in the computed statistics and song history."
                    } else {
                        "Doing this will hide this artist from every computed statistics and song history."
                    }
                }}
            </span>
            <div class="simple-dialog-content-actions">
                <button type="button" class="button button-contained button-danger" on:click=answer>
                    "I understand, "
                    {verb}
                    " "
                    {artist_name.clone()}
                </button>
            </div>
            </div>
        </Modal>
    }
}
