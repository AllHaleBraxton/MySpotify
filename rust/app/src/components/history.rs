//! Everything that was played, newest first.

use leptos::prelude::*;

use super::{
    card::Card,
    endless::{Endless, EndlessRows},
    selection::{Selectable, Selection, SelectionMenu},
    track_rows::{HistoryHeader, HistoryRow},
};
use crate::{api::stats, state::state, ui::Checkbox};

const HOW_TO_SELECT: &str = "You can select tracks by clicking them, ctrl-clicking them to add to \
    the selection. You can also use shift-click to expand your selection";

#[component]
pub fn History() -> impl IntoView {
    let state = state();
    let interval = state.resolved_interval();
    let follow = RwSignal::new(true);
    let plays = Endless::new(
        move || {
            let interval = follow.get().then(|| interval.get().interval);
            (state.token(), interval)
        },
        |(token, interval), offset, limit| stats::history(token, interval, offset, limit),
    );
    let selection = Selection::new();
    Effect::new(move |_| {
        plays.list().track();
        selection.clear();
    });
    let track_id = move |index: usize| {
        let items = plays.items.read_untracked();
        items
            .get(index)
            .map(|(_, entry)| entry.details.track.id.clone())
    };
    let choice = view! {
        <label class="checkbox-with-text">
            <Checkbox checked=follow on_change=move |checked| follow.set(checked) />
            <span class="text text-normal">"Follow interval"</span>
        </label>
    };
    view! {
        <Card title="Your history" info=HOW_TO_SELECT right=choice.into_any()>
            <EndlessRows
                of=plays
                header=view! { <HistoryHeader /> }.into_any()
                row=move |(index, entry)| {
                    view! {
                        <Selectable selection=selection index=index>
                            <HistoryRow entry=entry />
                        </Selectable>
                    }
                        .into_any()
                }
            />
        </Card>
        <SelectionMenu selection=selection track_id=track_id />
    }
}
