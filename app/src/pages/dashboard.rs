//! The start page and the page with all charts.

use leptos::prelude::*;

use crate::{
    components::{
        ArtistDistribution, ArtistsListened, AverageArtistsPerSong, AverageReleaseDate, BestArtist,
        BestArtists, BestOfHour, BestSong, DifferentArtistsPer, Header, History, ListeningByHour,
        SongsListened, SongsListenedPer, TimeListened, TimeListenedPer,
    },
    state::state,
};

#[component]
pub fn Home() -> impl IntoView {
    const CHART: &str = "home-timelisten";
    let state = state();
    let welcome = move || {
        let user = state.user.read();
        let name = user.as_ref().map_or("", |user| &user.username);
        format!("Welcome, {name} 🎉")
    };
    view! {
        <Header
            title=welcome
            tiny_title="Welcome"
            subtitle="Here is what happened for the period you chose on the right"
        />
        <div class="home-content">
            <div class="columns columns-stretch">
                <div class="lg-4">
                    <SongsListened />
                </div>
                <div class="md-6 lg-4">
                    <TimeListened />
                </div>
                <div class="md-6 lg-4">
                    <ArtistsListened />
                </div>
                <div class="md-6 lg-8">
                    <TimeListenedPer class=CHART />
                </div>
                <div class="md-6 lg-4">
                    <BestArtist />
                </div>
                <div class="md-6 lg-8">
                    <ListeningByHour class=CHART />
                </div>
                <div class="md-6 lg-4">
                    <BestSong />
                </div>
                <div>
                    <History />
                </div>
            </div>
        </div>
    }
}

#[component]
pub fn AllStats() -> impl IntoView {
    const CHART: &str = "all-stats-chart";
    let charts = [
        view! { <BestArtists class=CHART /> }.into_any(),
        view! { <ListeningByHour class=CHART /> }.into_any(),
        view! { <ArtistDistribution class=CHART /> }.into_any(),
        view! { <BestOfHour class=CHART /> }.into_any(),
        view! { <SongsListenedPer class=CHART /> }.into_any(),
        view! { <TimeListenedPer class=CHART /> }.into_any(),
        view! { <DifferentArtistsPer class=CHART /> }.into_any(),
        view! { <AverageReleaseDate class=CHART /> }.into_any(),
        view! { <AverageArtistsPerSong class=CHART /> }.into_any(),
    ];
    view! {
        <Header
            title="All stats"
            subtitle="You can find here all kind of stats based on the time span on the right"
        />
        <div class="all-stats-content">
            <div class="columns">
                {charts.map(|chart| view! { <div class="lg-6">{chart}</div> }).collect_view()}
            </div>
        </div>
    }
}
