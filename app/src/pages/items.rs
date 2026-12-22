//! The pages of a single artist, album and track.

use std::sync::Arc;

use chrono::{NaiveDate, NaiveTime};
use leptos::prelude::*;
use leptos_router::hooks::use_params_map;
use shared::{
    catalog::{Album, Artist, Image, Track},
    pages::{AlbumPage, ArtistListening, ArtistPage, TrackPage},
    play::{FirstAndLast, HistoryEntry},
    stats::{BestPeriod, Counted, HourListening, ItemKind, Rank, RankedItem},
};

use crate::{
    api::catalog,
    charts::{Chart, Series, Shape, Tip},
    components::{
        ArtistLinks, BlacklistDialog, Card, ChartCard, FullscreenCentered, Header, ItemLink,
        MoreMenu, TwoLines, per_hour,
    },
    numbers::{duration, minutes, percent_of},
    state::{PlaylistDraft, state},
    ui::{Icon, IconSize, IdealImage, Loaded, Spinner, Svg, dates::DateWriter, fetched},
};

/// Tracks in a playlist of an artist, unless one chooses another number
const ARTIST_PLAYLIST_COUNT: i64 = 10;

fn id_in_path() -> Memo<String> {
    let params = use_params_map();
    Memo::new(move |_| params.read().get("id").unwrap_or_default())
}

fn loading() -> AnyView {
    view! {
        <FullscreenCentered>
            <Spinner />
            <h3 class="text text-big">"Loading your stats"</h3>
        </FullscreenCentered>
    }
    .into_any()
}

fn never_played(what: &str) -> AnyView {
    let text = format!("You never listened to this {what}, might be someone else registered");
    view! {
        <FullscreenCentered>
            <h3 class="text text-big">{text}</h3>
        </FullscreenCentered>
    }
    .into_any()
}

#[component]
fn HeaderImage(images: Vec<Image>, alt: &'static str) -> impl IntoView {
    view! { <IdealImage class="item-stats-headerimage" images=images size=60 alt=alt /> }
}

#[component]
pub fn ArtistStats() -> impl IntoView {
    let state = state();
    let id = id_in_path();
    let page = fetched(
        move || (state.token(), id.get()),
        |(token, id)| catalog::load_artist(token, id),
    );
    let show = |page: ArtistPage| match page.listening {
        Some(listening) => {
            view! { <ArtistDetails artist=page.artist listening=listening /> }.into_any()
        }
        None => never_played("artist"),
    };
    view! { <Loaded from=page loading=loading children=show /> }
}

#[component]
fn ArtistDetails(artist: Artist, listening: ArtistListening) -> impl IntoView {
    let state = state();
    let Artist {
        id,
        name,
        genres,
        images,
        ..
    } = artist;
    let ArtistListening {
        first_and_last: FirstAndLast { first, last },
        top_tracks,
        top_albums,
        best_months,
        total,
        by_hour,
    } = listening;

    let blacklisting = RwSignal::new(false);
    let menu = (!state.is_guest_untracked()).then(|| {
        let artist_id = id.clone();
        let shown_id = id.clone();
        view! {
            <MoreMenu>
                <button
                    type="button"
                    class="button three-points-destructive"
                    on:click=move |_| blacklisting.set(true)
                >
                    {
                        let hidden = state.is_blacklisted(&shown_id);
                        if hidden { "Unblacklist" } else { "Blacklist" }
                    }
                </button>
            </MoreMenu>
            <BlacklistDialog open=blacklisting artist_id=artist_id artist_name=name.clone() />
        }
        .into_any()
    });
    let playlist = (!state.is_guest_untracked()).then(|| {
        let artist_id = id.clone();
        let create = Callback::new(move |()| {
            let artist_id = artist_id.clone();
            state.playlist_draft.set(Some(PlaylistDraft::TopOfArtist {
                artist_id,
                count: ARTIST_PLAYLIST_COUNT,
            }));
        });
        view! {
            <MoreMenu>
                <button type="button" class="button" on:click=move |_| create.run(())>
                    "Create playlist"
                </button>
            </MoreMenu>
        }
        .into_any()
    });

    let writer = state.dates();
    let played = move |entry: HistoryEntry, what: &'static str| {
        let images = entry.details.album.map(|album| album.images);
        let track = entry.details.track;
        let link = view! { <ItemLink kind=ItemKind::Track id=track.id name=track.name /> };
        let date = writer.listened_at(entry.play.played_at);
        view! {
            <div class="first-and-last-item">
                <TwoLines
                    image=view! { <IdealImage images=images.unwrap_or_default() size=48 /> }
                    first=link
                    second=format!("{what} listened on {date}")
                />
            </div>
        }
    };
    let tracks = top_tracks.into_iter().map(|Counted { item, count }| {
        let link =
            view! { <ItemLink kind=ItemKind::Track id=item.track.id name=item.track.name /> };
        (item.album.images, link.into_any(), count)
    });
    let albums = top_albums.into_iter().map(|Counted { item, count }| {
        let link = view! { <ItemLink kind=ItemKind::Album id=item.id name=item.name /> };
        (item.images, link.into_any(), count)
    });

    view! {
        <Header
            left=view! { <HeaderImage images=images alt="Artist" /> }.into_any()
            right=menu.into_any()
            title=name.clone()
            subtitle=genres.join(", ")
            hide_interval=true
        />
        <div class="item-stats-content">
            <div class="item-stats-header">
                <RankOf kind=ItemKind::Artist id=id />
            </div>
            <div class="columns">
                <div class="lg-6 columns">
                    <Card title="Songs listened">
                        <strong class="text text-big">{total.count}</strong>
                    </Card>
                    <Card title="First and last time listened">
                        {played(last, "Last")}
                        {played(first, "First")}
                    </Card>
                    <BestMonths name=name months=best_months />
                    <ByHour hours=by_hour />
                </div>
                <div class="lg-6 columns">
                    <Card title="Most listened tracks" right=playlist.into_any()>
                        {ranking(tracks)}
                    </Card>
                    <Card title="Most listened albums">{ranking(albums)}</Card>
                </div>
            </div>
        </div>
    }
}

/// Images, names and numbers of plays below each other
fn ranking(items: impl Iterator<Item = (Vec<Image>, AnyView, i64)>) -> impl IntoView {
    items
        .enumerate()
        .map(|(index, (images, name, count))| {
            view! {
                <div class="item-stats-ml">
                    <strong class="text text-big item-stats-mlrank">"#" {index + 1}</strong>
                    <TwoLines
                        image=view! { <IdealImage images=images size=48 alt="album cover" /> }
                        first=name
                        second=format!("{count} times")
                    />
                </div>
            }
        })
        .collect_view()
}

#[component]
fn BestMonths(name: String, months: Vec<BestPeriod>) -> impl IntoView {
    let writer = state().dates();
    let months = months.into_iter().take(2).map(move |best| {
        let share = percent_of(best.count, best.total, 0);
        view! {
            <div class="item-stats-bestperiod">
                <strong class="text text-normal">{month_name(writer, &best)}</strong>
                <span class="text text-normal">
                    {format!("{} times ({share}% of total time)", best.count)}
                </span>
            </div>
        }
    });
    view! {
        <Card title=format!("Top two months you listened to {name}")>{months.collect_view()}</Card>
    }
}

fn month_name(writer: DateWriter, best: &BestPeriod) -> String {
    NaiveDate::from_ymd_opt(best.period.year, best.period.month.unwrap_or(1), 1)
        .map_or_else(String::new, |day| {
            writer.month_name_year(day.and_time(NaiveTime::MIN))
        })
}

#[component]
fn ByHour(hours: Vec<HourListening>) -> impl IntoView {
    const TITLE: &str = "Day repartition of your listening";
    let counts = Arc::new(per_hour(&hours, |hour| (hour.hour, hour.count)));
    let durations = per_hour(&hours, |hour| (hour.hour, hour.duration_ms));
    let total: i64 = counts.iter().sum();
    let total_duration: i64 = durations.iter().sum();
    let shares: Vec<_> = counts
        .iter()
        .map(|count| percent_of(*count, total, 1))
        .collect();
    let series = vec![Series {
        color: "var(--primary)",
        values: shares.clone(),
    }];
    let tip = move |index: usize| {
        let (share, count) = (shares.get(index)?, counts.get(index)?);
        let time = minutes(*durations.get(index)?);
        let total_time = minutes(total_duration);
        Some(Tip::new(
            format!("{index}h"),
            format!(
                "{share}% of your listening\n{count} out of {total} songs\n\
                 {time} out of {total_time} minutes"
            ),
        ))
    };
    view! {
        <ChartCard title=TITLE class="item-stats-chart">
            <Chart
                label=TITLE
                shape=Shape::Bars
                series=series
                x_label=|index: usize| index.to_string()
                y_label=|value: f64| value.to_string()
                tip=tip
            />
        </ChartCard>
    }
}

#[component]
pub fn AlbumStats() -> impl IntoView {
    let state = state();
    let id = id_in_path();
    let page = fetched(
        move || (state.token(), id.get()),
        |(token, id)| catalog::load_album(token, id),
    );
    view! { <Loaded from=page loading=loading children=album_details /> }
}

fn album_details(page: AlbumPage) -> AnyView {
    let AlbumPage {
        album,
        artists,
        first_and_last,
        tracks,
    } = page;
    let Some(FirstAndLast { first, last }) = first_and_last else {
        return never_played("album");
    };
    let writer = state().dates();
    let cover = album.images.clone();
    let played = move |entry: HistoryEntry, what: &'static str| {
        let track = entry.details.track;
        let link = view! { <ItemLink kind=ItemKind::Track id=track.id name=track.name /> };
        let date = writer.listened_at(entry.play.played_at);
        view! {
            <div class="first-and-last-item">
                <TwoLines
                    image=view! { <IdealImage images=cover.clone() size=48 /> }
                    first=link
                    second=format!("{what} listened on {date}")
                />
            </div>
        }
    };
    let time: i64 = tracks
        .iter()
        .map(|counted| i64::from(counted.item.duration_ms))
        .sum();
    let length = format!("{} ({} tracks)", duration(time), tracks.len());
    let covers = album.images.clone();
    let tracks = tracks.into_iter().map(move |Counted { item, count }| {
        let link = view! { <ItemLink kind=ItemKind::Track id=item.id name=item.name /> };
        (covers.clone(), link.into_any(), count)
    });
    let subtitle = view! { <ArtistLinks artists=artists.clone() class="text text-normal" /> };
    view! {
        <Header
            left=view! { <HeaderImage images=album.images alt="Album" /> }.into_any()
            title=album.name
            subtitle=subtitle
            hide_interval=true
        />
        <div class="item-stats-content">
            <div class="item-stats-header">
                <RankOf kind=ItemKind::Album id=album.id />
            </div>
            <div class="columns">
                <div class="lg-6 columns">
                    <Card title="Context" content_class="item-stats-context">
                        <div class="item-stats-artists">
                            {artists
                                .into_iter()
                                .map(|artist| view! { <ArtistLines artist=artist /> })
                                .collect_view()}
                        </div>
                        <TwoLines
                            image=view! {
                                <Svg icon=Icon::Timelapse size=IconSize::Large class="icon-primary" />
                            }
                            first=length
                            second="Total duration"
                        />
                    </Card>
                    <Card title="First and last time listened">
                        {played(last, "Last")} {played(first, "First")}
                    </Card>
                </div>
                <div class="lg-6">
                    <Card title="Most listened tracks">{ranking(tracks)}</Card>
                </div>
            </div>
        </div>
    }
    .into_any()
}

#[component]
fn ArtistLines(artist: Artist) -> impl IntoView {
    view! {
        <TwoLines
            image=view! { <IdealImage images=artist.images size=48 /> }
            first=view! { <ItemLink kind=ItemKind::Artist id=artist.id name=artist.name /> }
            second="Artist"
        />
    }
}

#[component]
pub fn TrackStats() -> impl IntoView {
    let state = state();
    let id = id_in_path();
    let page = fetched(
        move || (state.token(), id.get()),
        |(token, id)| catalog::load_track(token, id),
    );
    view! { <Loaded from=page loading=loading children=track_details /> }
}

fn track_details(page: TrackPage) -> AnyView {
    let TrackPage {
        track,
        album,
        artist,
        listening,
    } = page;
    let Some(listening) = listening else {
        return never_played("song");
    };
    let writer = state().dates();
    let covers = album.as_ref().map(|album| album.images.clone());
    let covers = covers.unwrap_or_default();
    let FirstAndLast { first, last } = listening.first_and_last;
    let (first, last) = (first.play.played_at, last.play.played_at);
    let played = move |date, what: &'static str| {
        view! {
            <div class="first-and-last-item">
                <div class="first-and-last-stat">
                    <span class="text text-normal">
                        <strong class="text">{what} " listened"</strong>
                        " on "
                        {writer.listened_at(date)}
                    </span>
                </div>
            </div>
        }
    };
    let name = track.name.clone();
    let recent_covers = covers.clone();
    let recent = listening.recent_plays.into_iter().map(move |play| {
        let date = writer.full(crate::ui::dates::to_local(play.played_at));
        view! {
            <TwoLines
                class="item-stats-recentitem"
                image=view! { <IdealImage images=recent_covers.clone() size=48 /> }
                first=name.clone()
                second=date
            />
        }
    });
    let subtitle = artist.clone().map(|artist| {
        view! { <ItemLink kind=ItemKind::Artist id=artist.id name=artist.name /> }
    });
    let Track { id, name, .. } = track;
    view! {
        <Header
            left=view! { <HeaderImage images=covers alt="Album" /> }.into_any()
            title=name.clone()
            subtitle=subtitle
            hide_interval=true
        />
        <div class="item-stats-content">
            <div class="item-stats-header">
                <RankOf kind=ItemKind::Track id=id />
            </div>
            <div class="columns">
                <div class="lg-6 columns">
                    <Card title="Context" content_class="item-stats-context">
                        {artist.map(|artist| view! { <ArtistLines artist=artist /> })}
                        {album
                            .map(|Album { id, name, images, .. }| {
                                view! {
                                    <TwoLines
                                        image=view! { <IdealImage images=images size=48 /> }
                                        first=view! {
                                            <ItemLink kind=ItemKind::Album id=id name=name />
                                        }
                                        second="Album"
                                    />
                                }
                            })}
                    </Card>
                    <Card title="Times listened">
                        <strong class="text text-big">{listening.count}</strong>
                    </Card>
                    <Card title="First and last time listened">
                        {(first != last).then(|| played(last, "Last"))} {played(first, "First")}
                    </Card>
                    <BestMonths name=name months=listening.best_months />
                </div>
                <div class="lg-6">
                    <Card title="Recently played on">{recent.collect_view()}</Card>
                </div>
            </div>
        </div>
    }
    .into_any()
}

/// The place of the item among all that were played, with its neighbors.
#[component]
fn RankOf(kind: ItemKind, id: String) -> impl IntoView {
    let state = state();
    let name = match kind {
        ItemKind::Artist => "Artist",
        ItemKind::Album => "Album",
        ItemKind::Track => "Song",
    };
    let rank = fetched(
        move || (state.token(), id.clone()),
        move |(token, id)| async move {
            let Some(rank) = catalog::rank_of(token.clone(), kind, id.clone()).await? else {
                return Ok(Vec::new());
            };
            let ids: Vec<_> = rank.around.iter().map(|item| item.id.clone()).collect();
            let names: Vec<(String, String)> = match kind {
                ItemKind::Artist => {
                    let artists = catalog::artists(token, ids).await?;
                    artists
                        .into_iter()
                        .map(|found| (found.id, found.name))
                        .collect()
                }
                ItemKind::Album => {
                    let albums = catalog::albums(token, ids).await?;
                    albums
                        .into_iter()
                        .map(|found| (found.id, found.name))
                        .collect()
                }
                ItemKind::Track => {
                    let tracks = catalog::tracks(token, ids).await?;
                    tracks
                        .into_iter()
                        .map(|found| (found.id, found.name))
                        .collect()
                }
            };
            Ok(places(&rank, &id, &names))
        },
    );
    let loading = move || {
        view! {
            <div class="rank-loading">
                <Spinner size=24 />
                <span class="text text-normal">{name} " rank is loading"</span>
            </div>
        }
    };
    let show = move |places: Vec<Neighbor>| {
        let places = places.into_iter().map(|place| {
            view! {
                <div class=format!("rank-rank {}", place.class)>
                    "#" {place.number} " "
                    <ItemLink kind=kind id=place.id name=place.name class="text-normal" />
                </div>
            }
        });
        view! { <div class="rank-ranks">{places.collect_view()}</div> }
    };
    view! { <Loaded from=rank loading=loading children=show /> }
}

#[derive(Debug, Clone, PartialEq)]
struct Neighbor {
    number: i64,
    id: String,
    name: String,
    class: &'static str,
}

fn places(rank: &Rank, id: &str, names: &[(String, String)]) -> Vec<Neighbor> {
    let position = rank.around.iter().position(|item| item.id == id);
    let (Some(index), Some(position)) = (rank.index, position) else {
        return Vec::new();
    };
    // The item itself has the number `index + 1`.
    let first = index + 1 - i64::try_from(position).unwrap_or_default();
    let numbered = (first..).zip(rank.around.iter().enumerate());
    let place = |(number, (place, item)): (i64, (usize, &RankedItem))| {
        let name = names.iter().find(|(id, _)| *id == item.id);
        Neighbor {
            number,
            id: item.id.clone(),
            name: name.map(|(_, name)| name.clone()).unwrap_or_default(),
            class: match place.cmp(&position) {
                std::cmp::Ordering::Less => "rank-before",
                std::cmp::Ordering::Equal => "rank-actual",
                std::cmp::Ordering::Greater => "rank-after",
            },
        }
    };
    numbered.map(place).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbors_are_numbered_around_the_item() {
        let around = ["a", "b", "c"].map(|id| RankedItem {
            id: id.to_owned(),
            count: 1,
        });
        let rank = |index| Rank {
            index: Some(index),
            is_first: index == 0,
            is_last: false,
            around: around.to_vec(),
        };
        let names = [("b".to_owned(), "Bee".to_owned())];
        let numbers = |places: Vec<Neighbor>| {
            let numbers = places.iter().map(|place| (place.number, place.class));
            numbers.collect::<Vec<_>>()
        };
        let middle = places(&rank(4), "b", &names);
        assert_eq!(middle[1].name, "Bee");
        assert_eq!(
            numbers(middle),
            [(4, "rank-before"), (5, "rank-actual"), (6, "rank-after")]
        );
        assert_eq!(
            numbers(places(&rank(0), "a", &names)),
            [(1, "rank-actual"), (2, "rank-after"), (3, "rank-after")]
        );
        assert_eq!(
            numbers(places(&rank(9), "c", &names)),
            [(8, "rank-before"), (9, "rank-before"), (10, "rank-actual")]
        );
    }
}
