//! The longest times without a pause.

use leptos::prelude::*;
use shared::stats::{ItemKind, Session};

use crate::{
    api::{catalog, tops},
    components::{Card, Header, ItemLink, PlayButton, TwoLines},
    state::state,
    ui::{Icon, Loaded, SpinnerBlock, Svg, dates::hours_and_minutes, fetched, fetched_unless},
};

#[component]
pub fn LongestSessions() -> impl IntoView {
    let state = state();
    let interval = state.resolved_interval();
    let sessions = fetched(
        move || (state.token(), interval.get().interval),
        |(token, interval)| tops::longest_sessions(token, interval),
    );
    let loading = || {
        view! {
            <div class="longest-sessions-loader">
                <SpinnerBlock text="Loading your longest sessions, this can take a bit of time" />
            </div>
        }
    };
    let show = |sessions: Vec<Session>| {
        let sessions: Vec<_> = sessions
            .into_iter()
            .filter(|session| !session.plays.is_empty())
            .collect();
        if sessions.is_empty() {
            return view! { <span class="text text-normal">"No longest session"</span> }.into_any();
        }
        view! {
            <Card title="5 longest sessions">
                {sessions
                    .into_iter()
                    .map(|session| view! { <SessionDetails session=session /> })
                    .collect_view()}
            </Card>
        }
        .into_any()
    };
    view! {
        <Header
            title="Longest sessions"
            subtitle="You can find here the 5 longest listening sessions you have been through"
        />
        <div class="longest-sessions-content">
            <Loaded from=sessions loading=loading children=show />
        </div>
    }
}

/// One line that opens to show the tracks.
#[component]
fn SessionDetails(session: Session) -> impl IntoView {
    let state = state();
    let Session { length_ms, plays } = session;
    let last_ms = plays.last().map_or(0, |last| last.play.duration_ms.into());
    let title = plays.first().map(|first| {
        format!(
            "{} for {} ({} songs)",
            state.dates().listened_at(first.play.played_at),
            hours_and_minutes(length_ms + last_ms),
            plays.len(),
        )
    });
    let open = RwSignal::new(false);
    let mut artist_ids: Vec<_> = plays
        .iter()
        .filter_map(|play| play.play.primary_artist_id.clone())
        .collect();
    artist_ids.sort_unstable();
    artist_ids.dedup();
    let artists = fetched_unless(
        move || open.get().then(|| (state.token(), artist_ids.clone())),
        |(token, ids)| catalog::artists(token, ids),
    );
    let plays = StoredValue::new(plays);
    let show = move |artists: Vec<shared::catalog::Artist>| {
        let row = |(index, play): (usize, shared::stats::SessionPlay)| {
            let artist = artists
                .iter()
                .find(|artist| Some(&artist.id) == play.play.primary_artist_id.as_ref())
                .cloned();
            let images = artist.as_ref().map(|artist| artist.images.clone());
            let track = play.track.map(|track| {
                view! { <ItemLink kind=ItemKind::Track id=track.id name=track.name /> }
            });
            let artist = artist.map(|artist| {
                view! {
                    <ItemLink
                        kind=ItemKind::Artist
                        id=artist.id
                        name=artist.name
                        class="text text-normal longest-session-artist"
                    />
                }
            });
            let cover = view! {
                <PlayButton track_id=play.play.track_id covers=images.unwrap_or_default() />
            };
            view! {
                <div class="play-button-holder longest-session-line">
                    <span class="text text-normal">"#" {index + 1}</span>
                    <TwoLines image=cover first=track second=artist />
                </div>
            }
        };
        plays
            .get_value()
            .into_iter()
            .enumerate()
            .map(row)
            .collect_view()
    };
    view! {
        <details
            class="accordion"
            on:toggle:target=move |event| open.set(event.target().open())
        >
            <summary>
                <span class="text text-normal">{title}</span>
                <Svg icon=Icon::Expand />
            </summary>
            <div class="accordion-content">
                <Loaded from=artists loading=|| view! { <SpinnerBlock /> } children=show />
            </div>
        </details>
    }
}
