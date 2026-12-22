//! Lists that load more when one scrolls to their end.

use std::time::Duration;

use leptos::{html, prelude::*, task::spawn_local};

use crate::{
    api::{Answer, ApiError},
    state::state,
    ui::{SpinnerBlock, is_near},
};

const PAGE: i64 = 20;
/// The browser needs a moment to notice that the end moved away.
const PAUSE: Duration = Duration::from_millis(100);

pub struct Endless<T: 'static> {
    /// With the number of the list, as others with the same positions follow
    pub items: RwSignal<Vec<(u32, T)>>,
    list: RwSignal<u32>,
    has_more: RwSignal<bool>,
    loading: RwSignal<bool>,
    error: RwSignal<Option<ApiError>>,
    load: StoredValue<Box<dyn Fn() + Send + Sync>>,
}

impl<T> Clone for Endless<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Endless<T> {}

impl<T: Send + Sync + 'static> Endless<T> {
    /// `fetch` gets the arguments, how many to leave out and how many to load.
    /// The list starts again when the arguments change.
    pub fn new<A, F>(
        arguments: impl Fn() -> A + Send + Sync + 'static,
        fetch: impl Fn(A, i64, i64) -> F + Send + Sync + 'static,
    ) -> Self
    where
        A: Clone + PartialEq + Send + Sync + 'static,
        F: Future<Output = Answer<Vec<T>>> + 'static,
    {
        let state = state();
        let arguments = Memo::new(move |_| arguments());
        let items = RwSignal::new(Vec::new());
        let list = RwSignal::new(0_u32);
        let has_more = RwSignal::new(true);
        let loading = RwSignal::new(false);
        let error = RwSignal::new(None);
        let load = move || {
            let number = list.get_untracked();
            let offset = i64::try_from(items.read_untracked().len()).unwrap_or(i64::MAX);
            let answer = fetch(arguments.get_untracked(), offset, PAGE);
            loading.set(true);
            spawn_local(async move {
                let answer = answer.await;
                // The page may be gone, or may show another list by now.
                if list.try_get_untracked() != Some(number) {
                    return;
                }
                state.check(&answer);
                match answer {
                    Ok(new) => {
                        has_more.set(i64::try_from(new.len()) == Ok(PAGE));
                        items
                            .update(|items| items.extend(new.into_iter().map(|new| (number, new))));
                    }
                    Err(problem) => {
                        has_more.set(false);
                        error.set(Some(problem));
                    }
                }
                set_timeout(
                    move || {
                        if list.try_get_untracked() == Some(number) {
                            loading.set(false);
                        }
                    },
                    PAUSE,
                );
            });
        };
        Effect::new(move |_| {
            arguments.track();
            list.update(|list| *list = list.wrapping_add(1));
            items.set(Vec::new());
            error.set(None);
            loading.set(false);
            has_more.set(true);
        });
        Self {
            items,
            list,
            has_more,
            loading,
            error,
            load: StoredValue::new(Box::new(load)),
        }
    }

    /// Changes when the list starts again.
    pub fn list(self) -> Signal<u32> {
        self.list.into()
    }
}

/// Draws the items below each other, and loads more when their end is near.
#[component]
pub fn EndlessRows<T>(
    of: Endless<T>,
    header: AnyView,
    /// Draws an item, given its position in the list.
    #[prop(into)]
    row: Callback<(usize, T), AnyView>,
) -> impl IntoView
where
    T: Clone + Send + Sync + 'static,
{
    let end = NodeRef::<html::Div>::new();
    let near = is_near(end);
    Effect::new(move |_| {
        of.list.track();
        if near.get() && of.has_more.get() && !of.loading.get() {
            of.load.with_value(|load| load());
        }
    });
    let rows = move || of.items.get().into_iter().enumerate().collect::<Vec<_>>();
    view! {
        <div class="grid-wrapper">
            {header}
            <For each=rows key=|(index, (list, _))| (*list, *index) let((index, (_, item)))>
                {row.run((index, item))}
            </For>
        </div>
        <div node_ref=end></div>
        <Show when=move || of.has_more.get()>
            <SpinnerBlock />
        </Show>
        {move || {
            of.error
                .get()
                .map(|error| {
                    view! {
                        <p class="load-error text text-normal" role="alert">
                            {error.to_string()}
                        </p>
                    }
                })
        }}
    }
    .into_any()
}
