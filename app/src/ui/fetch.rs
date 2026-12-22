//! Data that a component asks the server for. Only the browser asks: most
//! requests depend on its time zone, so the server draws placeholders.

use leptos::{prelude::*, task::spawn_local};

use crate::{api::Answer, state::state};

#[derive(Debug)]
pub struct Fetched<T: 'static> {
    /// `None` until the first answer.
    pub value: RwSignal<Option<Answer<T>>>,
    pub loading: RwSignal<bool>,
}

impl<T> Clone for Fetched<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Fetched<T> {}

impl<T: Clone + Send + Sync + 'static> Fetched<T> {
    /// The answer, if it came and is not an error.
    pub fn ok(self) -> Option<T> {
        self.value.get()?.ok()
    }
}

/// Fetches again when the arguments change, and forgets the old value.
pub fn fetched<A, T, F>(
    arguments: impl Fn() -> A + Send + Sync + 'static,
    fetch: impl Fn(A) -> F + Send + Sync + 'static,
) -> Fetched<T>
where
    A: Clone + PartialEq + Send + Sync + 'static,
    T: Send + Sync + 'static,
    F: Future<Output = Answer<T>> + 'static,
{
    start(move || Some(arguments()), fetch, false)
}

/// Fetches while there are arguments. The old value stays until the new one
/// comes, so that a list does not flicker while someone types.
pub fn fetched_unless<A, T, F>(
    arguments: impl Fn() -> Option<A> + Send + Sync + 'static,
    fetch: impl Fn(A) -> F + Send + Sync + 'static,
) -> Fetched<T>
where
    A: Clone + PartialEq + Send + Sync + 'static,
    T: Send + Sync + 'static,
    F: Future<Output = Answer<T>> + 'static,
{
    start(arguments, fetch, true)
}

fn start<A, T, F>(
    arguments: impl Fn() -> Option<A> + Send + Sync + 'static,
    fetch: impl Fn(A) -> F + Send + Sync + 'static,
    keep: bool,
) -> Fetched<T>
where
    A: Clone + PartialEq + Send + Sync + 'static,
    T: Send + Sync + 'static,
    F: Future<Output = Answer<T>> + 'static,
{
    let state = state();
    let fetched = Fetched {
        value: RwSignal::new(None),
        loading: RwSignal::new(false),
    };
    let arguments = Memo::new(move |_| arguments());
    let latest = StoredValue::new(0_u32);
    Effect::new(move |_| {
        let arguments = arguments.get();
        let request = latest.get_value().wrapping_add(1);
        latest.set_value(request);
        fetched.loading.set(arguments.is_some());
        if arguments.is_none() || !keep {
            fetched.value.set(None);
        }
        let Some(arguments) = arguments else {
            return;
        };
        let answer = fetch(arguments);
        spawn_local(async move {
            let answer = answer.await;
            // The page may be gone, or may have asked for something else since.
            if latest.try_get_value() != Some(request) {
                return;
            }
            state.check(&answer);
            fetched.loading.set(false);
            fetched.value.set(Some(answer));
        });
    });
    fetched
}

/// Shows `loading` until there is a value, and what went wrong if there is none.
#[component]
pub fn Loaded<T, V, C>(
    from: Fetched<T>,
    #[prop(into)] loading: ViewFn,
    children: C,
) -> impl IntoView
where
    T: Clone + Send + Sync + 'static,
    V: IntoView + 'static,
    C: Fn(T) -> V + Send + Sync + 'static,
{
    view! {
        <ErrorBoundary fallback=|errors| {
            let messages = move || {
                let errors = errors.get();
                errors.iter().map(|(_, error)| error.to_string()).collect::<Vec<_>>().join(" ")
            };
            view! { <p class="load-error text text-normal" role="alert">{messages}</p> }
        }>
            {move || match from.value.get() {
                None => Ok(loading.run()),
                Some(Ok(value)) => Ok(children(value).into_any()),
                Some(Err(error)) => Err(error),
            }}
        </ErrorBoundary>
    }
}
