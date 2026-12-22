//! The REST routes that widgets and other apps use, with the original's paths,
//! parameters and JSON. They are open to a logged-in user and, with `?token=`,
//! to holders of a public link.

use axum::{
    Json, Router,
    extract::{FromRequestParts, Path, State},
    http::request::Parts,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use shared::{
    stats::{Interval, ItemKind, TimeSplit},
    user::User,
};

use super::{params::Params, shapes};
use crate::{
    api::ApiError,
    server::{
        auth,
        db::{
            catalog, instance, plays,
            stats::{self, Listener},
            users,
        },
        pages,
        state::AppState,
    },
};

type Answer = Result<Json<Value>, ApiError>;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me", get(me))
        .route("/accounts", get(accounts))
        .route("/global/preferences", get(preferences))
        .route("/spotify/gethistory", get(history))
        .route("/spotify/listened_to", get(listened_to))
        .route("/spotify/most_listened", get(most_listened))
        .route("/spotify/most_listened_artist", get(most_listened_artists))
        // The original has two queries for the same ranking.
        .route("/spotify/best_artists_per", get(most_listened_artists))
        .route("/spotify/songs_per", get(songs_per))
        .route("/spotify/time_per", get(time_per))
        .route("/spotify/album_date_ratio", get(album_date_ratio))
        .route("/spotify/feat_ratio", get(feat_ratio))
        .route("/spotify/different_artists_per", get(different_artists))
        .route("/spotify/time_per_hour_of_day", get(by_hour))
        .route("/spotify/top/songs", top(ItemKind::Track))
        .route("/spotify/top/albums", top(ItemKind::Album))
        .route("/spotify/top/artists", top(ItemKind::Artist))
        .route(
            "/spotify/top/hour-repartition/songs",
            best_of_hour(ItemKind::Track),
        )
        .route(
            "/spotify/top/hour-repartition/albums",
            best_of_hour(ItemKind::Album),
        )
        .route(
            "/spotify/top/hour-repartition/artists",
            best_of_hour(ItemKind::Artist),
        )
        .route("/spotify/top/sessions", get(sessions))
        .route("/artist/{id}", get(artists))
        .route("/artist/{id}/stats", get(artist_stats))
        .route("/artist/{id}/rank", rank(ItemKind::Artist))
        .route("/artist/search/{query}", get(search_artists))
        .route("/album/{id}", get(albums))
        .route("/album/{id}/stats", get(album_stats))
        .route("/album/{id}/rank", rank(ItemKind::Album))
        .route("/track/{id}", get(tracks))
        .route("/track/{id}/stats", get(track_stats))
        .route("/track/{id}/rank", rank(ItemKind::Track))
        .route("/search/{query}", get(search))
}

/// The user whose data is asked for. Handlers with this argument answer 401 to
/// everyone else.
struct Guest(User);

impl FromRequestParts<AppState> for Guest {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        optional_guest(parts, state)
            .await?
            .map(Self)
            .ok_or(ApiError::NotLogged)
    }
}

struct OptionalGuest(Option<User>);

impl FromRequestParts<AppState> for OptionalGuest {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        optional_guest(parts, state).await.map(Self)
    }
}

async fn optional_guest(parts: &mut Parts, state: &AppState) -> Result<Option<User>, ApiError> {
    let Ok(params) = Params::from_request_parts(parts, state).await;
    auth::guest_user(state, &parts.headers, params.get("token")).await
}

/// A guest, an interval and how to split it: what most statistics need.
struct Request {
    state: AppState,
    user: User,
    interval: Interval,
    split: TimeSplit,
    params: Params,
}

impl Request {
    fn listener(&self) -> Listener<'_> {
        Listener::new(&self.user, &self.state.config.timezone)
    }
}

impl FromRequestParts<AppState> for Request {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let Guest(user) = Guest::from_request_parts(parts, state).await?;
        let Ok(params) = Params::from_request_parts(parts, state).await;
        Ok(Self {
            state: state.clone(),
            user,
            interval: params.interval()?,
            split: params.split()?,
            params,
        })
    }
}

async fn me(OptionalGuest(user): OptionalGuest) -> Json<Value> {
    Json(match user {
        Some(user) => json!({ "status": true, "user": shapes::user(&user) }),
        None => json!({ "status": false }),
    })
}

async fn accounts(State(state): State<AppState>, _: Guest) -> Answer {
    let accounts = users::accounts(&state.db).await?;
    Ok(Json(accounts.iter().map(shapes::account).collect()))
}

async fn preferences(State(state): State<AppState>) -> Answer {
    let preferences = instance::preferences(&state.db).await?;
    Ok(Json(json!({
        "allowRegistrations": preferences.allow_registrations,
        "allowAffinity": preferences.allow_affinity,
    })))
}

async fn history(State(state): State<AppState>, Guest(user): Guest, params: Params) -> Answer {
    let limit = params.number("number", 1..=20)?;
    let offset = params.number("offset", 0..=i64::MAX)?;
    let (Some(limit), Some(offset)) = (limit, offset) else {
        return Err(ApiError::Malformed);
    };
    let interval = params.optional_interval()?;
    let entries = plays::history(&state.db, user.id, interval, offset, limit).await?;
    Ok(Json(
        entries
            .iter()
            .map(|entry| shapes::history_entry(user.id, entry))
            .collect(),
    ))
}

/// The original returns only the first day's count, although it is documented
/// as the number of songs in the interval.
async fn listened_to(request: Request) -> Answer {
    let listener = request.listener();
    let total = stats::songs_per(
        &request.state.db,
        listener,
        request.interval,
        TimeSplit::All,
    )
    .await?;
    let count = total.first().map_or(0, |total| total.value.count);
    Ok(Json(json!({ "count": count })))
}

async fn most_listened(r: Request) -> Answer {
    let rows = stats::most_listened_songs(&r.state.db, r.listener(), r.interval, r.split).await?;
    Ok(Json(shapes::rankings(
        rows,
        "tracks",
        shapes::track_with_album,
    )))
}

async fn most_listened_artists(r: Request) -> Answer {
    let rows = stats::most_listened_artists(&r.state.db, r.listener(), r.interval, r.split).await?;
    Ok(Json(shapes::rankings(rows, "artists", shapes::artist)))
}

async fn different_artists(r: Request) -> Answer {
    let rows = stats::different_artists(&r.state.db, r.listener(), r.interval, r.split).await?;
    let mut answer = shapes::rankings(rows, "artists", shapes::artist);
    for period in answer.as_array_mut().into_iter().flatten() {
        period["differents"] = json!(period["artists"].as_array().map(Vec::len));
    }
    Ok(Json(answer))
}

async fn songs_per(r: Request) -> Answer {
    let rows = stats::songs_per(&r.state.db, r.listener(), r.interval, r.split).await?;
    Ok(Json(shapes::periods(
        rows,
        |songs| json!({ "count": songs.count, "differents": songs.differents }),
    )))
}

async fn time_per(r: Request) -> Answer {
    let rows = stats::time_per(&r.state.db, r.listener(), r.interval, r.split).await?;
    Ok(Json(shapes::periods(
        rows,
        |time| json!({ "count": time.duration_ms }),
    )))
}

async fn album_date_ratio(r: Request) -> Answer {
    let rows = stats::average_release_year(&r.state.db, r.listener(), r.interval, r.split).await?;
    Ok(Json(shapes::periods(
        rows,
        |average| json!({ "totalYear": average.year, "count": average.count }),
    )))
}

async fn feat_ratio(r: Request) -> Answer {
    let rows = stats::featurings(&r.state.db, r.listener(), r.interval, r.split).await?;
    Ok(Json(shapes::periods(rows, |featurings| {
        let [one, two, three, four, five] = featurings.by_artist_count;
        json!({
            "1": one, "2": two, "3": three, "4": four, "5": five,
            "totalPeople": featurings.total_artists,
            "count": featurings.count,
            "average": featurings.average,
        })
    })))
}

async fn by_hour(r: Request) -> Answer {
    let hours = stats::by_hour(&r.state.db, r.listener(), r.interval).await?;
    Ok(Json(
        hours
            .iter()
            .map(|hour| json!({ "_id": hour.hour, "count": hour.count }))
            .collect(),
    ))
}

fn top(kind: ItemKind) -> axum::routing::MethodRouter<AppState> {
    get(move |r: Request| async move {
        let limit = r.params.number("nb", 1..=30)?.ok_or(ApiError::Malformed)?;
        let offset = r.params.number("offset", 0..=i64::MAX)?.unwrap_or(0);
        let top = stats::top(&r.state.db, r.listener(), r.interval, kind, offset, limit).await?;
        Answer::Ok(Json(top.iter().map(shapes::top_item).collect()))
    })
}

fn best_of_hour(kind: ItemKind) -> axum::routing::MethodRouter<AppState> {
    get(move |r: Request| async move {
        let hours = stats::best_of_hour(&r.state.db, r.listener(), r.interval, kind).await?;
        Answer::Ok(Json(hours.iter().map(shapes::best_of_hour).collect()))
    })
}

async fn sessions(r: Request) -> Answer {
    let sessions = stats::longest_sessions(&r.state.db, r.user.id, r.interval).await?;
    Ok(Json(
        sessions
            .iter()
            .map(|session| shapes::session(r.user.id, session))
            .collect(),
    ))
}

/// `/artist/{id}`, `/album/{id}` and `/track/{id}` take several ids, separated
/// by commas.
fn found<T>(items: impl Iterator<Item = T>, shape: impl Fn(&T) -> Value) -> Answer {
    let items: Vec<_> = items.map(|item| shape(&item)).collect();
    if items.is_empty() {
        return Err(ApiError::NotFound);
    }
    Ok(Json(Value::Array(items)))
}

fn split_ids(ids: &str) -> Vec<String> {
    ids.split(',').map(str::to_owned).collect()
}

async fn artists(State(state): State<AppState>, _: Guest, Path(ids): Path<String>) -> Answer {
    let ids = split_ids(&ids);
    let mut artists = catalog::artists(&state.db, &ids).await?;
    found(
        ids.iter().filter_map(|id| artists.remove(id)),
        shapes::artist,
    )
}

async fn albums(State(state): State<AppState>, _: Guest, Path(ids): Path<String>) -> Answer {
    let ids = split_ids(&ids);
    let mut albums = catalog::albums(&state.db, &ids).await?;
    found(ids.iter().filter_map(|id| albums.remove(id)), shapes::album)
}

async fn tracks(State(state): State<AppState>, _: Guest, Path(ids): Path<String>) -> Answer {
    let ids = split_ids(&ids);
    let mut tracks = catalog::tracks(&state.db, &ids).await?;
    found(ids.iter().filter_map(|id| tracks.remove(id)), shapes::track)
}

async fn artist_stats(
    State(state): State<AppState>,
    Guest(user): Guest,
    Path(id): Path<String>,
) -> Answer {
    let page = pages::artist(&state, &user, &id).await?;
    Ok(Json(shapes::artist_page(user.id, &page)))
}

async fn album_stats(
    State(state): State<AppState>,
    Guest(user): Guest,
    Path(id): Path<String>,
) -> Answer {
    let page = pages::album(&state, &user, &id).await?;
    Ok(Json(shapes::album_page(user.id, &page)))
}

async fn track_stats(
    State(state): State<AppState>,
    Guest(user): Guest,
    Path(id): Path<String>,
) -> Answer {
    let page = pages::track(&state, &user, &id).await?;
    Ok(Json(shapes::track_page(user.id, &page)))
}

fn rank(kind: ItemKind) -> axum::routing::MethodRouter<AppState> {
    get(
        move |State(state): State<AppState>, Guest(user): Guest, Path(id): Path<String>| async move {
            let rank = pages::rank(&state, &user, kind, &id).await?;
            Ok::<Response, ApiError>(match rank {
                Some(rank) => Json(shapes::rank(&rank)).into_response(),
                // An empty answer, for a user without plays.
                None => ().into_response(),
            })
        },
    )
}

async fn search_artists(
    State(state): State<AppState>,
    _: Guest,
    Path(text): Path<String>,
) -> Answer {
    pages::check_search(&text)?;
    let artists = catalog::search_artists(&state.db, &text).await?;
    Ok(Json(artists.iter().map(shapes::artist).collect()))
}

async fn search(State(state): State<AppState>, _: Guest, Path(text): Path<String>) -> Answer {
    let results = pages::search(&state, &text).await?;
    Ok(Json(shapes::search(&results)))
}
