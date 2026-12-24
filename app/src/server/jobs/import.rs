//! Imports listening history from Spotify's export files.

use std::{
    collections::HashMap,
    future::Future,
    time::{Duration, Instant},
};

use chrono::{DateTime, Duration as Span, Utc};
use reqwest::StatusCode;
use shared::{
    catalog::Track,
    import::{ImportJob, ImportKind, ImportStatus},
};
use uuid::Uuid;

use super::{
    export_files::{self, Listen, Unreadable, Wanted, before_brackets, without_accents},
    import_mongo,
    uploads::{self, Uploads},
};
use crate::{
    api::ApiError,
    server::{
        db::{
            catalog, import_jobs,
            plays::{self, NewPlay},
            users,
        },
        mongo_import::ImportError,
        spotify::{SpotifyError, ingest},
        state::AppState,
    },
};

const PLAYS_BATCH: usize = 20;
/// Progress is stored at least this often, also when nothing is imported.
const ITEMS_BATCH: usize = 200;
/// The two export formats and the poller time the same play differently.
const SAME_PLAY: Span = Span::seconds(60);
const ATTEMPTS: u32 = 10;
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// If Spotify refuses this many searches in a row, the names are not the reason.
const MAX_REFUSED: u32 = 20;
/// Long imports show their progress in the log, without filling it.
const LOG_EVERY: Duration = Duration::from_secs(10);

/// Checks the files and starts importing them. Returns the id of the job.
pub async fn start(
    state: &AppState,
    user_id: Uuid,
    kind: ImportKind,
    files: Uploads,
) -> Result<Uuid, ApiError> {
    require_spotify(state, user_id).await?;
    let listens = read_files(state, kind, files.names())
        .await?
        .map_err(|_| ApiError::UnreadableImport)?;
    let total = i32::try_from(listens.len()).map_err(|_| ApiError::UnreadableImport)?;
    let job_id = import_jobs::create(&state.db, user_id, kind, total, files.names())
        .await?
        .ok_or(ApiError::AlreadyImporting)?;
    files.keep();
    run_in_background(
        state,
        user_id,
        job_id,
        kind,
        import(state.clone(), user_id, job_id, listens, 0),
    );
    Ok(job_id)
}

/// Continues a failed import where it stopped.
pub async fn retry(state: &AppState, user_id: Uuid, job_id: Uuid) -> Result<(), ApiError> {
    let job = failed_job(state, user_id, job_id).await?;
    let files = import_jobs::file_paths(&state.db, user_id, job_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    if files.is_empty() {
        // The connection string of a database is not stored.
        return Err(ApiError::Malformed);
    }
    if job.kind == ImportKind::MongoDb {
        return import_mongo::retry(state, user_id, &job, &files).await;
    }
    require_spotify(state, user_id).await?;
    let Ok(listens) = read_files(state, job.kind, &files).await? else {
        remove(state, user_id, job_id).await?;
        return Err(ApiError::UnreadableImport);
    };
    restart(state, job_id).await?;
    let done = usize::try_from(job.current).unwrap_or_default();
    run_in_background(
        state,
        user_id,
        job_id,
        job.kind,
        import(state.clone(), user_id, job_id, listens, done),
    );
    Ok(())
}

/// Marks a failed import as running again.
pub(super) async fn restart(state: &AppState, job_id: Uuid) -> Result<(), ApiError> {
    let restarted = import_jobs::change_status(
        &state.db,
        job_id,
        ImportStatus::Failure,
        ImportStatus::Progress,
    )
    .await;
    match restarted {
        Ok(true) => Ok(()),
        // Someone else retried or removed it in the meantime.
        Ok(false) => Err(ApiError::Malformed),
        Err(error) if is_conflict(&error) => Err(ApiError::AlreadyImporting),
        Err(error) => Err(error.into()),
    }
}

/// Gives up on a failed import and deletes its files.
pub async fn remove(state: &AppState, user_id: Uuid, job_id: Uuid) -> Result<(), ApiError> {
    failed_job(state, user_id, job_id).await?;
    let files = import_jobs::file_paths(&state.db, user_id, job_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    // Only one of two requests at the same time gets to delete, and never while
    // a retry reads the files.
    let removed = import_jobs::change_status(
        &state.db,
        job_id,
        ImportStatus::Failure,
        ImportStatus::FailureRemoved,
    )
    .await?;
    if !removed {
        return Err(ApiError::Malformed);
    }
    uploads::delete(&state.config.import_dir, &files);
    Ok(())
}

/// The files of all imports of a user.
pub async fn files_of(state: &AppState, user_id: Uuid) -> Result<Vec<String>, ApiError> {
    let mut names = Vec::new();
    for job in import_jobs::list(&state.db, user_id).await? {
        let files = import_jobs::file_paths(&state.db, user_id, job.id).await?;
        names.extend(files.unwrap_or_default());
    }
    Ok(names)
}

pub fn delete_files(state: &AppState, names: &[String]) {
    uploads::delete(&state.config.import_dir, names);
}

async fn failed_job(state: &AppState, user_id: Uuid, job_id: Uuid) -> Result<ImportJob, ApiError> {
    let jobs = import_jobs::list(&state.db, user_id).await?;
    let job = jobs
        .into_iter()
        .find(|job| job.id == job_id)
        .ok_or(ApiError::NotFound)?;
    if job.status == ImportStatus::Failure {
        Ok(job)
    } else {
        Err(ApiError::Malformed)
    }
}

async fn require_spotify(state: &AppState, user_id: Uuid) -> Result<(), ApiError> {
    let tokens = users::tokens(&state.db, user_id).await?;
    if tokens.is_some_and(|tokens| tokens.refresh_token.is_some()) {
        Ok(())
    } else {
        Err(ApiError::SpotifyLoginRequired)
    }
}

fn is_conflict(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .is_some_and(|error| error.is_unique_violation())
}

type Listens = Vec<Option<Listen>>;

async fn read_files(
    state: &AppState,
    kind: ImportKind,
    names: &[String],
) -> Result<Result<Listens, Unreadable>, ApiError> {
    let paths: Vec<_> = names
        .iter()
        .map(|name| state.config.import_dir.join(name))
        .collect();
    // Parsing many megabytes would hold up other requests.
    tokio::task::spawn_blocking(move || {
        let mut listens = Vec::new();
        for path in paths {
            let file = std::fs::read(path).map_err(|error| {
                tracing::error!(%error, "cannot open an import file");
                Unreadable
            })?;
            listens.append(&mut export_files::parse(kind, &file)?);
        }
        Ok(listens)
    })
    .await
    .map_err(|_| ApiError::Internal)
}

/// Runs a job and stores how it ended.
pub(super) fn run_in_background(
    state: &AppState,
    user_id: Uuid,
    job_id: Uuid,
    kind: ImportKind,
    job: impl Future<Output = Result<(), JobError>> + Send + 'static,
) {
    let state = state.clone();
    tracing::info!(%job_id, %kind, "import started");
    let work = tokio::spawn(job);
    tokio::spawn(async move {
        let success = match work.await {
            Ok(Ok(())) => {
                tracing::info!(%job_id, "import finished");
                true
            }
            Ok(Err(error)) => {
                tracing::error!(%job_id, %error, "import failed, it can be retried in the settings");
                false
            }
            Err(_) => {
                tracing::error!(%job_id, "import stopped by a bug");
                false
            }
        };
        if let Err(error) = finish(&state, user_id, job_id, success).await {
            tracing::error!(%job_id, %error, "cannot store the end of an import");
        }
        state.metrics.import_finished(kind, user_id, success);
    });
}

async fn finish(state: &AppState, user_id: Uuid, job_id: Uuid, success: bool) -> sqlx::Result<()> {
    if !success {
        import_jobs::change_status(
            &state.db,
            job_id,
            ImportStatus::Progress,
            ImportStatus::Failure,
        )
        .await?;
        return Ok(());
    }
    let files = import_jobs::file_paths(&state.db, user_id, job_id).await?;
    import_jobs::change_status(
        &state.db,
        job_id,
        ImportStatus::Progress,
        ImportStatus::Success,
    )
    .await?;
    uploads::delete(&state.config.import_dir, &files.unwrap_or_default());
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum JobError {
    #[error(transparent)]
    Spotify(#[from] SpotifyError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("cannot read from MongoDB: {0}")]
    MongoDb(&'static str),
    #[error(transparent)]
    Import(#[from] ImportError),
}

/// `done` items were handled before.
async fn import(
    state: AppState,
    user_id: Uuid,
    job_id: Uuid,
    listens: Listens,
    done: usize,
) -> Result<(), JobError> {
    let mut import = Import {
        known: HashMap::new(),
        refused: 0,
        state,
        user_id,
        job_id,
        last_logged: Instant::now(),
    };
    import.run(&listens, done).await
}

struct Import {
    state: AppState,
    user_id: Uuid,
    job_id: Uuid,
    /// Tracks by how the files name them. `None` for those Spotify lacks.
    known: HashMap<Wanted, Option<Track>>,
    /// How many of the last searches Spotify refused.
    refused: u32,
    last_logged: Instant,
}

impl Import {
    async fn run(&mut self, listens: &[Option<Listen>], done: usize) -> Result<(), JobError> {
        let mut batch: Vec<(Track, DateTime<Utc>)> = Vec::new();
        let mut stored = done;
        for (index, listen) in listens.iter().enumerate().skip(done) {
            if let Some(listen) = listen
                && let Some(track) = self.resolve(&listen.wanted).await?
            {
                batch.push((track, listen.at));
            }
            let handled = index + 1;
            if batch.len() >= PLAYS_BATCH
                || handled - stored >= ITEMS_BATCH
                || handled == listens.len()
            {
                self.store(&std::mem::take(&mut batch)).await?;
                self.report(handled, listens.len()).await?;
                stored = handled;
            }
        }
        Ok(())
    }

    async fn report(&mut self, handled: usize, total: usize) -> Result<(), JobError> {
        if self.last_logged.elapsed() >= LOG_EVERY {
            tracing::info!(job_id = %self.job_id, "importing... ({handled}/{total})");
            self.last_logged = Instant::now();
        }
        let number = |count| i32::try_from(count).unwrap_or(i32::MAX);
        import_jobs::set_progress(&self.state.db, self.job_id, number(handled), number(total))
            .await?;
        Ok(())
    }

    async fn resolve(&mut self, wanted: &Wanted) -> Result<Option<Track>, JobError> {
        if let Some(known) = self.known.get(wanted) {
            return Ok(known.clone());
        }
        let track = match wanted {
            Wanted::Id(id) => self.find(id).await?,
            Wanted::Named { track, artist } => self.search(track, artist).await?,
        };
        if track.is_none() {
            tracing::warn!(job_id = %self.job_id, "a track in the import is not on Spotify");
        }
        if self.known.len() >= self.state.config.import_cache_size {
            self.known.clear();
        }
        self.known.insert(wanted.clone(), track.clone());
        Ok(track)
    }

    /// Asks Spotify only for tracks that are not stored yet.
    async fn find(&self, id: &str) -> Result<Option<Track>, JobError> {
        let ids = [id.to_owned()];
        if let Some(track) = catalog::tracks(&self.state.db, &ids).await?.remove(id) {
            return Ok(Some(track));
        }
        let client = self.state.spotify.as_user(&self.state.db, self.user_id);
        Ok(patiently(|| client.track(id)).await?)
    }

    async fn search(&mut self, track: &str, artist: &str) -> Result<Option<Track>, JobError> {
        let client = self.state.spotify.as_user(&self.state.db, self.user_id);
        let names = [
            (without_accents(track), without_accents(artist)),
            (
                without_accents(&before_brackets(track)),
                without_accents(&before_brackets(artist)),
            ),
        ];
        for (track, artist) in &names {
            let found = match patiently(|| client.search(track, artist)).await {
                Err(SpotifyError::Refused { status, .. })
                    if status == StatusCode::BAD_REQUEST && self.refused < MAX_REFUSED =>
                {
                    self.refused += 1;
                    tracing::warn!(job_id = %self.job_id, "Spotify refused to search for a track");
                    None
                }
                found => {
                    let found = found?;
                    self.refused = 0;
                    found
                }
            };
            if found.is_some() || names[0] == names[1] {
                return Ok(found);
            }
        }
        Ok(None)
    }

    /// Blacklisted artists are handled by `plays::insert`.
    async fn store(&self, batch: &[(Track, DateTime<Utc>)]) -> Result<(), JobError> {
        let mut new_plays: Vec<NewPlay> = Vec::new();
        for (track, at) in batch {
            let repeated = new_plays
                .iter()
                .any(|play| play.track_id == track.id && (play.played_at - *at).abs() < SAME_PLAY);
            if !repeated
                && !plays::exists_close_to(&self.state.db, self.user_id, &track.id, *at, SAME_PLAY)
                    .await?
            {
                new_plays.push(NewPlay::of(self.user_id, track, *at));
            }
        }
        if new_plays.is_empty() {
            return Ok(());
        }
        let tracks: Vec<_> = batch.iter().map(|(track, _)| track.clone()).collect();
        let missing = patiently(|| ingest::missing(&self.state, self.user_id, &tracks)).await?;
        let mut tx = self.state.db.begin().await?;
        catalog::insert_artists(&mut tx, &missing.artists).await?;
        catalog::insert_albums(&mut tx, &missing.albums).await?;
        catalog::insert_tracks(&mut tx, &missing.tracks).await?;
        plays::insert(&mut tx, &new_plays).await?;
        tx.commit().await?;
        Ok(())
    }
}

/// Imports run for hours, so they wait out problems of Spotify.
async fn patiently<T, F>(mut request: impl FnMut() -> F) -> Result<T, SpotifyError>
where
    F: Future<Output = Result<T, SpotifyError>>,
{
    let mut attempt = 1;
    loop {
        match request().await {
            Err(SpotifyError::RateLimited { kind, wait }) => {
                tracing::warn!(kind, seconds = wait.as_secs(), "import waits for Spotify");
                tokio::time::sleep(wait).await;
            }
            Err(error) if error.is_temporary() && attempt < ATTEMPTS => {
                tracing::warn!(attempt, %error, "import tries again soon");
                attempt += 1;
                tokio::time::sleep(RETRY_AFTER).await;
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use tokio::time::Instant;

    use super::*;

    fn refused(status: StatusCode) -> SpotifyError {
        SpotifyError::Refused {
            status,
            message: String::new(),
            reason: None,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn waits_out_problems_of_spotify() -> Result<(), SpotifyError> {
        let start = Instant::now();
        let calls = Cell::new(0);
        let result = patiently(|| {
            calls.set(calls.get() + 1);
            let answer = match calls.get() {
                1 => Err(refused(StatusCode::BAD_GATEWAY)),
                2 => Err(SpotifyError::RateLimited {
                    kind: "search",
                    wait: Duration::from_secs(3600),
                }),
                call => Ok(call),
            };
            std::future::ready(answer)
        })
        .await?;
        assert_eq!(result, 3);
        assert_eq!(start.elapsed().as_secs(), 30 + 3600);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn gives_up_in_the_end_or_when_waiting_cannot_help() {
        for (status, expected_calls) in [
            (StatusCode::BAD_GATEWAY, ATTEMPTS),
            (StatusCode::FORBIDDEN, 1),
        ] {
            let calls = Cell::new(0);
            let result: Result<(), _> = patiently(|| {
                calls.set(calls.get() + 1);
                std::future::ready(Err(refused(status)))
            })
            .await;
            assert!(result.is_err());
            assert_eq!(calls.get(), expected_calls);
        }
    }
}
