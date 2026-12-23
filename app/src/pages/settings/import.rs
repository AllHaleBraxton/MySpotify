//! Brings listening history in: from the files that Spotify sends on request,
//! or from the database of the original application.

use std::time::Duration;

use leptos::{ev::KeyboardEvent, html, prelude::*, task::spawn_local};
use shared::import::{ImportJob, ImportKind, ImportStatus, UnknownAccounts};

use super::Line;
use crate::{
    api::imports,
    components::{Card, MoreMenu},
    state::state,
    ui::{LoadingButton, Select, Spinner},
    upload,
};

const REFRESH_EVERY: Duration = Duration::from_secs(2);

#[component]
pub fn Importer() -> impl IntoView {
    let state = state();
    let kind = RwSignal::new(ImportKind::Privacy);
    let running = Memo::new(move |_| {
        let imports = state.imports.read();
        let mut imports = imports.iter().flatten();
        imports
            .find(|job| job.status == ImportStatus::Progress)
            .cloned()
    });
    let is_running = Memo::new(move |_| running.read().is_some());

    Effect::new(move |_| state.load_imports());
    let timer = StoredValue::new(None::<IntervalHandle>);
    let stop = move || {
        if let Some(timer) = timer.try_update_value(Option::take).flatten() {
            timer.clear();
        }
    };
    Effect::new(move |_| {
        stop();
        if is_running.get() {
            let new = set_interval_with_handle(move || state.load_imports(), REFRESH_EVERY);
            timer.set_value(new.ok());
        }
    });
    on_cleanup(stop);

    let is_admin = Memo::new(move |_| state.user.read().as_ref().is_some_and(|user| user.admin));
    let options = move || {
        let mut options = vec![
            (ImportKind::Privacy, "Account data".to_owned()),
            (
                ImportKind::FullPrivacy,
                "Extended streaming history".to_owned(),
            ),
        ];
        if is_admin.get() {
            options.push((ImportKind::MongoDb, "MongoDB".to_owned()));
        }
        options
    };
    let form = move || match kind.get() {
        ImportKind::Privacy => view! { <Files of=&PRIVACY /> }.into_any(),
        ImportKind::FullPrivacy => view! { <Files of=&FULL_PRIVACY /> }.into_any(),
        ImportKind::MongoDb => view! { <MongoDb /> }.into_any(),
    };
    let progress = move || {
        running.get().map(|job| {
            view! {
                <span class="text text-normal importer-progress">
                    {format!("Importing {} of {}", job.current, job.total)}
                </span>
                <progress class="progress" max=job.total.max(1) value=job.current></progress>
            }
        })
    };
    let not_loaded = move || match state.imports_error.get() {
        None => view! { <Spinner /> }.into_any(),
        Some(error) => view! {
            <p class="load-error text text-normal" role="alert">{error.to_string()}</p>
        }
        .into_any(),
    };
    view! {
        <Card title="Import data">
            <Show when=move || state.imports.read().is_some() fallback=move || not_loaded>
                {progress}
                <Show when=move || !is_running.get()>
                    <Select
                        label="Import type"
                        outlined=true
                        class="importer-selectimport"
                        value=kind
                        options=Signal::derive(options)
                        on_change=move |chosen| kind.set(chosen)
                    />
                    {form}
                </Show>
                <ImportHistory />
            </Show>
        </Card>
    }
}

/// One of the exports that Spotify offers, or a backup.
struct Export {
    kind: ImportKind,
    /// How the names of its files start. Empty if they can have any name.
    prefix: &'static str,
    /// What the file chooser offers. Empty for all files.
    accept: &'static str,
    multiple: bool,
    button: &'static str,
    explain: fn() -> AnyView,
}

static PRIVACY: Export = Export {
    kind: ImportKind::Privacy,
    prefix: "StreamingHistory",
    accept: ".json",
    multiple: true,
    button: "Select your StreamingHistoryX.json files",
    explain: || {
        view! {
            "Here you can import previous data from Spotify privacy data. You can request them "
            <a
                target="_blank"
                href="https://www.spotify.com/us/account/privacy/"
                rel="noreferrer noopener"
            >
                "here"
            </a>
            ". It usually takes a week for them to get back to you. Once received, upload here your files beginning with "
            <code>"StreamingHistory"</code>
            "."
        }
        .into_any()
    },
};

static FULL_PRIVACY: Export = Export {
    kind: ImportKind::FullPrivacy,
    prefix: "Streaming_History_Audio",
    accept: ".json",
    multiple: true,
    button: "Select your Streaming_History_Audio.json files",
    explain: || {
        view! {
            "Here you can import previous data from Spotify privacy data. This is the data you requested by mail specifically asking for extended data. It usually takes a few weeks for them to get back to you. Once received, upload here your files beginning with\u{a0}"
            <code>"Streaming_History_Audio"</code>
            "."
            <br />
            "Read more\u{a0}"
            <a
                target="_blank"
                href="https://www.spotify.com/account/privacy/"
                rel="noreferrer noopener"
            >
                "here"
            </a>
        }
        .into_any()
    },
};

static BACKUP: Export = Export {
    kind: ImportKind::MongoDb,
    prefix: "",
    accept: "",
    multiple: false,
    button: "Select your backup file",
    explain: || {
        view! {
            "Here you can import everything from the original Your Spotify: all accounts with their settings, history and Spotify access. Upload a backup of its MongoDB database, made with\u{a0}"
            <code>"mongodump --archive"</code>
            ", with or without\u{a0}"
            <code>"--gzip"</code>
            ". It needs version 1.20.1 of the original application, started at least once."
            <br />
            "Importing again only adds what is missing. The uploaded file is deleted when the import succeeds."
        }
        .into_any()
    },
};

#[component]
fn Files(
    of: &'static Export,
    /// Only for backups
    #[prop(optional)]
    unknown: Option<RwSignal<UnknownAccounts>>,
) -> impl IntoView {
    let state = state();
    let input = NodeRef::<html::Input>::new();
    let names = RwSignal::new(Vec::<String>::new());
    let loading = RwSignal::new(false);
    let submit = move |()| {
        let Some(files) = input.get_untracked().and_then(|input| input.files()) else {
            return;
        };
        loading.set(true);
        let unknown = unknown.map(|unknown| unknown.get_untracked());
        spawn_local(async move {
            let answer = upload::send(of.kind, &files, unknown).await;
            state.import_started(&answer);
            loading.try_set(false);
        });
    };
    let verdict = move || {
        let names = names.read();
        if names.is_empty() || of.prefix.is_empty() {
            None
        } else if names.iter().all(|name| name.starts_with(of.prefix)) {
            let text = "Everything looks fine for the import to work";
            Some(view! { <span class="text text-normal importer-noalert">{text}</span> }.into_any())
        } else {
            let warning = view! {
                <span class="text text-normal importer-alert">
                    "Some files do not begin with " <code>{of.prefix}</code>
                    ", import might not work"
                </span>
            };
            Some(warning.into_any())
        }
    };
    view! {
        <span class="text text-normal importer-explanation">{(of.explain)()}</span>
        <label class="button file-button">
            <input
                node_ref=input
                class="visually-hidden"
                type="file"
                accept=of.accept
                multiple=of.multiple
                on:change:target=move |event| names.set(upload::names(&event.target()))
            />
            {of.button}
        </label>
        {move || {
            names
                .get()
                .into_iter()
                .map(|name| view! { <div class="text text-normal">{name}</div> })
                .collect_view()
        }}
        {verdict}
        <Show when=move || !names.read().is_empty()>
            <div class="importer-button">
                <LoadingButton loading=loading on_click=submit>
                    "Import"
                </LoadingButton>
            </div>
        </Show>
    }
}

/// Both ways bring in the same.
#[component]
fn MongoDb() -> impl IntoView {
    let from_backup = RwSignal::new(true);
    let options = [(true, "Backup file"), (false, "Running database")];
    let options = options.map(|(way, name)| (way, name.to_owned())).to_vec();
    let unknown = RwSignal::new(UnknownAccounts::Refuse);
    let choices = [
        (UnknownAccounts::Refuse, "Ask me first"),
        (UnknownAccounts::Mine, "Put into my account"),
        (UnknownAccounts::Create, "Add as new accounts"),
    ];
    let choices = choices.map(|(choice, name)| (choice, name.to_owned()));
    view! {
        <Select
            label="Import from"
            outlined=true
            class="importer-selectimport"
            value=from_backup
            options=Signal::stored(options)
            on_change=move |chosen| from_backup.set(chosen)
        />
        <Select
            label="Unknown accounts"
            outlined=true
            class="importer-selectimport"
            value=unknown
            options=Signal::stored(choices.to_vec())
            on_change=move |chosen| unknown.set(chosen)
        />
        <span class="text text-normal importer-explanation">
            "Accounts are matched by their Spotify user ID, which Spotify can change. An account is unknown if nobody here has its ID."
        </span>
        <Show
            when=move || from_backup.get()
            fallback=move || view! { <Connection unknown=unknown /> }
        >
            <Files of=&BACKUP unknown=unknown />
        </Show>
    }
}

/// The connection string can contain a password. It stays in the input and
/// leaves it when it is sent: no signal, storage or address ever holds it.
#[component]
fn Connection(unknown: RwSignal<UnknownAccounts>) -> impl IntoView {
    let state = state();
    let input = NodeRef::<html::Input>::new();
    let is_empty = RwSignal::new(true);
    let loading = RwSignal::new(false);
    let submit = move || {
        let Some(input) = input.get_untracked() else {
            return;
        };
        let connection_string = input.value().trim().to_owned();
        if connection_string.is_empty() || loading.get_untracked() {
            return;
        }
        input.set_value("");
        is_empty.set(true);
        loading.set(true);
        let unknown = unknown.get_untracked();
        spawn_local(async move {
            let answer = imports::import_from_mongodb(connection_string, unknown).await;
            state.import_started(&answer);
            loading.try_set(false);
        });
    };
    // Not a form: browsers offer to save the passwords of forms.
    let on_key = move |event: KeyboardEvent| {
        if event.key() == "Enter" {
            submit();
        }
    };
    view! {
        <span class="text text-normal importer-explanation">
            "Here you can import everything from the MongoDB database of the original Your Spotify: all accounts with their settings, history and Spotify access. The old database is only read. It needs version 1.20.1 of the original application, started at least once."
        </span>
        <span class="text text-normal importer-explanation">
            "The connection string is used once and not stored. The database must be reachable from this server. Importing again only adds what is missing."
        </span>
        <span class="input input-wide">
            <input
                node_ref=input
                type="password"
                autocomplete="off"
                autocapitalize="off"
                spellcheck="false"
                data-1p-ignore="true"
                data-lpignore="true"
                aria-label="MongoDB connection string"
                placeholder="mongodb://user:password@host:27017/your_spotify"
                on:input:target=move |event| is_empty.set(event.target().value().trim().is_empty())
                on:keydown=on_key
            />
        </span>
        <div class="importer-button">
            <LoadingButton loading=loading disabled=is_empty on_click=move |()| submit()>
                "Import"
            </LoadingButton>
        </div>
    }
}

fn status(job: &ImportJob) -> &'static str {
    match job.status {
        ImportStatus::Progress => "In progress",
        ImportStatus::Success => "Success",
        ImportStatus::Failure => "Failed",
        ImportStatus::FailureRemoved => "Failed and cleaned",
    }
}

#[component]
fn ImportHistory() -> impl IntoView {
    let state = state();
    let line = move |job: ImportJob| {
        let left = view! {
            "Import of "
            {state.dates().listened_at(job.created_at)}
            <span class="text text-normal import-history-importertype">
                "from " {job.kind.to_string()}
            </span>
        };
        let id = job.id;
        // A connection string is not kept, so there is nothing to try again with.
        let can_retry = job.has_files;
        let menu = (job.status == ImportStatus::Failure).then(|| {
            view! {
                <MoreMenu>
                    {can_retry
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    class="button"
                                    on:click=move |_| state.retry_import(id)
                                >
                                    "Retry"
                                </button>
                            }
                        })}
                    <button
                        type="button"
                        class="button three-points-destructive"
                        on:click=move |_| state.remove_import(id)
                    >
                        "Clean up"
                    </button>
                </MoreMenu>
            }
        });
        let right = view! {
            <div class="import-history-right">
                <span class="text text-normal">
                    {format!("{} ({}/{})", status(&job), job.current, job.total)}
                </span>
                {menu}
            </div>
        };
        view! { <Line left=left right=right /> }
    };
    move || {
        let imports = state.imports.get().filter(|imports| !imports.is_empty())?;
        Some(view! {
            <div class="import-history-importhistory">
                <h3 class="text text-big">"Import history"</h3>
                {imports.into_iter().map(line).collect_view()}
            </div>
        })
    }
}
