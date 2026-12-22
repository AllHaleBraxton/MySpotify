//! Chooses the interval of the statistics.

use leptos::prelude::*;
use shared::stats::Interval;

use super::range_picker::{Range, RangePicker};
use crate::{
    state::IntervalChoice,
    ui::{Dialog, Icon, RadioButton, Select, Svg, dates},
};

/// Radio buttons, or a list in windows of at most 1250 px.
#[component]
pub fn IntervalSelector(
    value: RwSignal<IntervalChoice>,
    on_change: RwSignal<IntervalChoice>,
    /// Always the list, in a frame.
    #[prop(optional)]
    tiny: bool,
) -> impl IntoView {
    let open = RwSignal::new(false);
    let range = RwSignal::new(Range::default());
    let is_custom = Memo::new(move |_| matches!(value.get(), IntervalChoice::Custom(_)));

    let apply = move |_| {
        let Range {
            start: Some(start),
            end: Some(end),
        } = range.get_untracked()
        else {
            return;
        };
        on_change.set(IntervalChoice::Custom(Interval {
            start: dates::to_utc(dates::start_of_day(start)),
            end: dates::to_utc(dates::end_of_day(end)),
        }));
        open.set(false);
    };

    // The last one, without dates, opens the dialog.
    let options: Vec<_> = IntervalChoice::NAMED
        .into_iter()
        .map(|choice| (Some(choice), choice.name().to_owned()))
        .chain([(None, "Custom".to_owned())])
        .collect();
    let choose = move |choice: Option<IntervalChoice>| match choice {
        Some(choice) => on_change.set(choice),
        None => open.set(true),
    };

    view! {
        {(!tiny)
            .then(|| {
                view! {
                    <div class="interval-selector-radiogroup">
                        <div class="choice-group" role="radiogroup" aria-label="Interval">
                            {IntervalChoice::NAMED
                                .map(|choice| {
                                    view! {
                                        <RadioButton
                                            name="interval"
                                            value=choice.name()
                                            checked=Signal::derive(move || value.get() == choice)
                                            on_choose=move |()| on_change.set(choice)
                                        />
                                    }
                                })
                                .collect_view()}
                        </div>
                        <button
                            type="button"
                            class="icon-button icon-button-small"
                            aria-label="Custom date range"
                            on:click=move |_| open.set(true)
                        >
                            <Svg icon=Signal::derive(move || {
                                if is_custom.get() { Icon::Settings } else { Icon::SettingsOutlined }
                            }) />
                        </button>
                    </div>
                }
            })}
        <div class:interval-selector-list=!tiny>
            <Select
                label="Interval"
                outlined=!tiny
                value=Signal::derive(move || (!is_custom.get()).then(|| value.get()))
                options=options
                on_change=choose
            />
        </div>
        <Dialog title="Custom date range" open=open on_close=move |()| open.set(false)>
            <div class="interval-selector-dialogcontent">
                <RangePicker value=range />
                <button
                    type="button"
                    class="button button-contained"
                    disabled=move || range.read().end.is_none()
                    on:click=apply
                >
                    "Apply"
                </button>
            </div>
        </Dialog>
    }
    .into_any()
}
