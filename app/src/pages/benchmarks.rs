//! Measures how long the server takes for each kind of question.

use std::pin::Pin;

use leptos::{prelude::*, task::spawn_local};
use shared::stats::{Interval, ItemKind, TimeSplit};

use crate::{
    api::{Answer, ApiError, PublicToken, catalog, stats, tops},
    components::{Card, Header},
    state::{State, state},
    ui::{Icon, Svg},
};

type Run = fn(PublicToken, Interval, Option<String>) -> Pin<Box<dyn Future<Output = Answer<()>>>>;

struct Request {
    title: &'static str,
    /// Needs the id of the most played item of this kind.
    needs: Option<ItemKind>,
    run: Run,
}

/// Calls a server function and forgets what it answers.
macro_rules! request {
    ($title:literal, |$token:ident, $interval:ident| $call:expr) => {
        Request {
            title: $title,
            needs: None,
            run: |$token, $interval, _| Box::pin(async move { $call.await.map(drop) }),
        }
    };
    ($title:literal, $kind:expr, |$token:ident, $id:ident| $call:expr) => {
        Request {
            title: $title,
            needs: Some($kind),
            run: |$token, _, id| {
                Box::pin(async move {
                    let $id = id.ok_or(ApiError::NotFound)?;
                    $call.await.map(drop)
                })
            },
        }
    };
}

const ALL: TimeSplit = TimeSplit::All;
const COUNT: i64 = 30;

const REQUESTS: [Request; 19] = [
    request!("Get tracks", |token, interval| stats::history(
        token,
        Some(interval),
        0,
        20
    )),
    request!("Get most listened", |token, interval| {
        stats::most_listened_songs(token, interval, ALL)
    }),
    request!("Get most listened artists", |token, interval| {
        stats::most_listened_artists(token, interval, ALL)
    }),
    request!("Get songs per", |token, interval| stats::songs_per(
        token, interval, ALL
    )),
    request!("Get time per", |token, interval| stats::time_per(
        token, interval, ALL
    )),
    request!("Get feat ratio", |token, interval| stats::artists_per_song(
        token, interval, ALL
    )),
    request!("Get album date ratio", |token, interval| {
        stats::release_years(token, interval, ALL)
    }),
    request!("Get different artists per", |token, interval| {
        stats::different_artists(token, interval, ALL)
    }),
    request!(
        "Get time per hour of day",
        |token, interval| stats::by_hour(token, interval)
    ),
    request!("Get best songs", |token, interval| tops::top(
        token,
        interval,
        ItemKind::Track,
        0,
        COUNT
    )),
    request!("Get best artists", |token, interval| tops::top(
        token,
        interval,
        ItemKind::Artist,
        0,
        COUNT
    )),
    request!("Get best albums", |token, interval| tops::top(
        token,
        interval,
        ItemKind::Album,
        0,
        COUNT
    )),
    request!("Get best songs of hour", |token, interval| {
        tops::best_by_hour(token, interval, ItemKind::Track)
    }),
    request!("Get best albums of hour", |token, interval| {
        tops::best_by_hour(token, interval, ItemKind::Album)
    }),
    request!("Get best artists of hour", |token, interval| {
        tops::best_by_hour(token, interval, ItemKind::Artist)
    }),
    request!("Get longest sessions", |token, interval| {
        tops::longest_sessions(token, interval)
    }),
    request!("Get artist page", ItemKind::Artist, |token, id| {
        catalog::load_artist(token, id)
    }),
    request!("Get album page", ItemKind::Album, |token, id| {
        catalog::load_album(token, id)
    }),
    request!("Get track page", ItemKind::Track, |token, id| {
        catalog::load_track(token, id)
    }),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Outcome {
    Running,
    Failed,
    /// In milliseconds
    Took(f64),
}

async fn measure(state: State, request: &Request, outcome: RwSignal<Option<Outcome>>) {
    outcome.try_set(Some(Outcome::Running));
    let token = state.token();
    let interval = untrack(|| state.resolved_interval().get()).interval;
    let id = match request.needs {
        Some(kind) => match tops::top(token.clone(), interval, kind, 0, 1).await {
            Ok(top) => top.into_iter().next().map(|item| item.id),
            Err(_) => None,
        },
        None => None,
    };
    let start = js_sys::Date::now();
    let result = match (request.run)(token, interval, id).await {
        Ok(()) => Outcome::Took(js_sys::Date::now() - start),
        Err(_) => Outcome::Failed,
    };
    outcome.try_set(Some(result));
}

#[component]
pub fn Benchmarks() -> impl IntoView {
    let state = state();
    let rows = REQUESTS.map(|request| (request, RwSignal::new(None::<Outcome>)));
    let rows = StoredValue::new(std::sync::Arc::new(rows));
    let run = move |index: usize| {
        let rows = rows.get_value();
        spawn_local(async move {
            if let Some((request, outcome)) = rows.get(index) {
                measure(state, request, *outcome).await;
            }
        });
    };
    // One after the other, or they would slow each other down.
    let run_all = move |_| {
        let rows = rows.get_value();
        spawn_local(async move {
            for (request, outcome) in rows.iter() {
                measure(state, request, *outcome).await;
            }
        });
    };
    let button = view! {
        <button type="button" class="button button-contained" on:click=run_all>
            "Run All"
        </button>
    };
    let table =
        move |(index, (request, outcome)): (usize, &(Request, RwSignal<Option<Outcome>>))| {
            let outcome = *outcome;
            let text = move || match outcome.get() {
                None => ().into_any(),
                Some(Outcome::Running) => view! { <i>"Loading..."</i> }.into_any(),
                Some(Outcome::Failed) => view! { <i>"Failed"</i> }.into_any(),
                Some(Outcome::Took(ms)) => format!("{ms}ms").into_any(),
            };
            view! {
                <tr>
                    <th scope="row">
                        <span class="text text-normal">{request.title}</span>
                    </th>
                    <td class="right">
                        <span class="text text-normal">{text}</span>
                    </td>
                    <td class="right benchmarks-action">
                        <button
                            type="button"
                            class="icon-button icon-button-success"
                            aria-label=format!("Run: {}", request.title)
                            on:click=move |_| run(index)
                        >
                            <Svg icon=Icon::Play />
                        </button>
                    </td>
                </tr>
            }
        };
    view! {
        <Header title="Benchmarks" subtitle="Analyze server queries time" />
        <Card title="Benchmarks" right=button.into_any()>
            <table class="table">
                <thead>
                    <tr>
                        <th>"Request"</th>
                        <th class="right">"Elapsed time"</th>
                        <th class="right benchmarks-action">"Actions"</th>
                    </tr>
                </thead>
                <tbody>{rows.get_value().iter().enumerate().map(table).collect_view()}</tbody>
            </table>
        </Card>
    }
}
