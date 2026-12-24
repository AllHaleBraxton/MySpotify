# Migration tracker: TypeScript to Rust

Source: `old/apps` (read-only reference, Your Spotify 1.20.1). Target: this workspace.
Paths of the original below, such as `apps/server` and `routes/index.ts`, are inside `old/`.
`[x]` means ported and verified, `[~]` in progress, `[ ]` not started.
"Rust module" columns are the planned location until a row is checked.

## Phases

| Status | Phase | Done when |
|---|---|---|
| [x] | 1. Discovery and scaffolding | Inventory below is written; `ssr` and `hydrate` targets build |
| [x] | 2. Schema and `sqlx` data layer | Migrations apply to an empty database; every query has a test against real PostgreSQL; the MongoDB import has been checked on a copy of real data |
| [x] | 3. Business logic, auth, external APIs | Login, polling, imports and every server function work without a UI |
| [x] | 4. Leptos UI | Every page below is ported and compared side by side with the original |
| [x] | 5. Self-hosted packaging | One image plus PostgreSQL runs the whole app from a compose file |

Each phase stops for approval before the next one starts.

## Decisions (2026-12-22)

1. **Database engine: PostgreSQL.** The source uses MongoDB through Mongoose, not a SQL ORM, so
   Phase 2 is a relational redesign and not a schema translation.
2. **Existing data: MongoDB is an import option in the app**, next to the two Spotify export
   formats. Design:
   - Admin only, because it brings in every user of the old instance. The form offers two ways:
     - **Backup file** (since 1.21.0-beta.1): made with `mongodump --archive`, with or without `--gzip`. The whole
       file is checked before the import starts, so one that was cut off is refused. It contains the Spotify
       tokens of all users, so it is deleted when the import succeeds. After a failure it stays in `IMPORT_DIR`
       for a retry, until it is cleaned up.
     - **Running database**: the admin enters a connection string. It can hold a password: it is never stored,
       logged or sent back to the browser. So a failed import cannot be retried and has to be started again.
   - Accounts match by Spotify id, and Spotify can change it (it recommends the newer `account_id` for linking
     accounts). So the admin chooses what happens to an unknown account: the import does not start (the default),
     its data goes into the admin's own account (only if there is exactly one, and the admin has no other in the
     source), or it becomes a new account. The choice is stored with the job, for a retry.
   - Settings, Admin can merge two accounts: plays and hidden artists move, the emptied account is deleted.
   - Runs as a background import job with progress. It can be run again: users match on Spotify id,
     catalog rows on their Spotify ids, and plays on user, track and time.
   - The old database is only read. It must already be migrated to 1.20.1.
   - Uses the `mongodb`, `bson` and `flate2` crates, in the server build only.
3. **REST API: the public and token-authenticated routes stay**, so third-party widgets and apps keep
   working. That is every route below with guard **none**, **guest** or **optional guest** that
   `apps/server/README.md` documents. They become thin `axum` handlers with the same paths,
   parameters and JSON shapes, and call the same core Rust functions as the server functions.
   Routes that need a login cookie become server functions only. Built in Phase 3.
4. **Plays are unique on `(user_id, track_id, played_at)`.** Every insert uses `ON CONFLICT DO
   NOTHING`, so running the MongoDB import again adds nothing twice.
5. **All 10 bug fixes listed under "Behavior to preserve or fix" are approved.**
6. **`IMPORT_DIR` holds uploaded import files**, default `./data/imports`, replacing `/tmp/imports`.
   Deployments mount it as a volume so that a failed import can be retried after the container is
   recreated.
7. **Wrapped is new and not part of the original** (since the version after 1.21.0-beta.1). It shows the year in slides.
   - The menu has it in December, for the current year, and in January, for the year that just ended. The months are in
     `year_shown_on` in `shared/src/wrapped.rs`. In other months, `/wrapped` only says when to come back.
   - It uses only plays from January 1 to November 30, in the time zone of the user's settings. Blacklisted artists are
     left out, and rankings use the user's metric, as on the other pages.
   - The slide about the last two months covers October and November together. The slide with past years counts
     January to November of each year too, so a year shows what its own Wrapped would have shown.
   - The song of each month is always by number of plays, whatever the metric.
   - The server chooses the year. Only the slide with past years asks for others, and not for later ones. Public links
     work too, and show the Wrapped of the owner of the link.
   - The menu is decided when a page is loaded, so a tab left open over the end of a month needs a reload.
   - Code: `shared/src/wrapped.rs`, `app/src/server/wrapped.rs`, `app/src/server/db/wrapped.rs`,
     `app/src/api/wrapped.rs`, `app/src/pages/wrapped.rs`. Tests: `app/tests/wrapped.rs`.

## Phase 1 scaffold

| Item | Choice |
|---|---|
| Toolchain | Rust 1.100.1, edition 2024, `wasm32-unknown-unknown` (`rust-toolchain.toml`) |
| Framework | `leptos` 0.8, `leptos_router` 0.8, `leptos_meta` 0.8, `leptos_axum` 0.8 |
| Server | `axum` 0.8, `tokio` 1, `tower-http` 0.6 (the version `leptos_axum` uses) |
| Database | `sqlx` 0.9, PostgreSQL features only. No TLS feature yet: connections to PostgreSQL are not encrypted |
| Crates | `app` (server binary and WASM library), `shared` (both targets) |
| `migrations/` | Plain directory for `sqlx::migrate!`, not a crate |
| Panics | `unwrap_used`, `expect_used` and `panic` are denied by Clippy |

Checked on 2026-12-22 in a `rust:1.100.1-bookworm` container with `cargo-leptos` 0.3.11:

- [x] Clippy passes for the server (`ssr`) and for WASM (`hydrate`); `cargo fmt --check` passes
- [x] `cargo leptos build --release` succeeds (270 KB WASM before compression)
- [x] The release binary serves the page, and the browser hydrates it without console errors
- [x] `sqlx`, `tokio`, `axum`, `hyper` and `tower` are absent from the WASM dependency graph

Rust is not installed on the development machine, and Docker sees the Google Drive folder as empty
when it is mounted. So the build copies the sources into a container. In PowerShell, from
the main folder:

```powershell
docker run -d --name myspotify-rust-build -w /work rust:1.100.1-bookworm sleep infinity
foreach ($item in "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".sqlx", "app", "shared", "migrations", "public") { docker cp $item myspotify-rust-build:/work/ }
docker exec myspotify-rust-build cargo check --locked -p app --features ssr
docker exec myspotify-rust-build cargo check --locked -p app --lib --features hydrate --target wasm32-unknown-unknown
```

If Rust is installed on Windows later, set `CARGO_TARGET_DIR` to a local folder so that build output
does not sync to Google Drive.

## Phase 2 result

| Part | Where |
|---|---|
| Schema | `migrations/0001_schema.sql`, `migrations/0002_time_bucket.sql`, `migrations/0003_unknown_accounts.sql`, `migrations/0004_session_version.sql` |
| Models used by server and browser | `shared/src/`. Spotify tokens are not among them |
| Queries | `app/src/server/db/`, checked against the schema at compile time |
| MongoDB import | `app/src/server/mongo_source.rs` (database or backup), `mongo_archive.rs` (the backup file) and `mongo_import.rs` (the mapping) |
| Tests | `app/tests/` |
| Query cache | `.sqlx/`, so that builds need no database. Commit it |

Checked on 2026-12-22 with PostgreSQL 18 and MongoDB 8:

- [x] All 25 tests pass: 4 unit tests, 15 for the database modules, 5 for the MongoDB import, and 1
      comparison with the original
- [x] The comparison imports 2,101 invented plays of two users from MongoDB. Every statistic, ranking
      and search it covers equals what the **original TypeScript queries** return for the same data
      (`app/tests/golden/`)
- [x] Seven deliberate mistakes in the code each made at least one test fail
- [x] Importing the same MongoDB database twice leaves every row unchanged
- [x] Clippy passes for both targets, and `cargo leptos build --release` works without a database. The
      WASM file is still 270 KB and contains no server crates
- [x] A copy of a real 1.20.1 database (86,002 plays, one user) imports in 7 seconds with nothing skipped.
      Every play, track, album and artist is identical in the compared fields, a second import adds
      nothing, and the statistics equal the original queries except for one bug there (next list)

Where the results differ from the original on purpose:

- Rankings with equal counts are always ordered by id. The original leaves the order open in some.
- Without plays, an affinity share is 0. A user selected twice counts once.
- The last admin cannot remove their own admin rights.
- Average release year skips albums without a release year.
- Longest sessions: when plays share a timestamp, the original sorts them inconsistently and can merge
  sessions that are days apart. Here the order is fixed. With a fixed order in a copy of the original
  query, both return the same sessions.

What the MongoDB import does with existing data:

- A user who already logged in here keeps their name, admin rights and Spotify tokens. Their old
  settings and blacklist are taken over by the first import only.
- Not copied: import history, global preferences and the JWT key, so everyone logs in again.
- Documents without a required field, and plays of deleted users, are skipped and counted.
- Two plays of the same track by the same user at the same millisecond become one.

To run the tests, start both databases next to the build container (see "Phase 1 scaffold"):

```powershell
docker network create myspotify-test
docker network connect myspotify-test myspotify-rust-build
docker run -d --name myspotify-pg --network myspotify-test -e POSTGRES_PASSWORD=postgres postgres:18
docker run -d --name myspotify-mongo --network myspotify-test mongo:8
foreach ($item in "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".sqlx", "app", "shared", "migrations", "public") { docker cp $item myspotify-rust-build:/work/ }
docker exec -e SQLX_OFFLINE=true -e DATABASE_URL=postgres://postgres:postgres@myspotify-pg/postgres -e MONGO_TEST_URL=mongodb://myspotify-mongo:27017 myspotify-rust-build cargo test --workspace --features app/ssr
```

After changing a query or a migration, update `.sqlx` with `cargo sqlx prepare --workspace -- --features app/ssr`.

## Phase 3 result

| Part | Where (`app/src/`) |
|---|---|
| Server functions, one file per topic | `api/` |
| Settings, sessions, guards | `server/config.rs`, `server/session.rs`, `server/auth.rs`, `server/call.rs` |
| Security headers, CSP nonce, CORS, access log | `server/http.rs` |
| Spotify login and Web API, request queue | `server/spotify/`, `server/routes/oauth.rs` |
| Poller, importers, startup repair | `server/jobs/` |
| REST routes and their original JSON | `server/routes/rest.rs`, `server/routes/shapes.rs` |

Checked on 2026-12-22:

- [x] All 68 tests pass: 18 unit tests, 21 for the database and MongoDB import from Phase 2, and 29 new ones that
      start the real server next to a stand-in for Spotify. No request went to the real Spotify, so the login
      with a real account is still to be tried
- [x] The REST routes return the same JSON as the **original server** for the same data, apart from the
      differences listed below (`app/tests/golden/rest.json`)
- [x] Twelve deliberate mistakes, among them one for each bug fix that Phase 3 completed except the blacklist
      and write lock, each made at least one test fail
- [x] In a real browser, a streamed test page hydrates and calls a server function without CSP errors, while
      an injected inline script is blocked
- [x] Clippy passes for both targets, and `cargo leptos build --release` works without a database. The WASM
      file is 270 KB, and contains no server crates, SQL or names of secret settings

**CSP.** Leptos makes a new 128-bit nonce for each page and puts it on every script. `set_page_policy` in
`server/http.rs` sends the header with the same nonce. Everything that is not a page gets
`default-src 'none'`. Styles keep the original's `'unsafe-inline'`, because `style` attributes cannot
carry a nonce.

**Secrets.** `Secret` (`server/secret.rs`) wraps the Spotify app secret, tokens, JWT key and connection
strings. It prints as `[hidden]` and cannot be serialized. `LOG_LEVEL` applies only to this application's
messages, as debug messages of the HTTP client and database drivers could contain secrets. The access log
leaves out queries, which can hold a login code or public token. `tests/secrets.rs` runs the app with
the debug log and searches the log and all answers.

Differences from the original on purpose:

- **Spotify's 2026 API changes.** Tracks are added to playlists through `/playlists/{id}/items` and playlists
  created through `/me/playlists`, because Spotify removed the old addresses
  ([guide](https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide)).
  Refresh tokens now end after six months
  ([announcement](https://developer.spotify.com/blog/2026-06-18-refresh-token-expiration)). The user then
  has to log in again, and is not polled until then.
- **The session cookie is `SameSite=Lax`, not `Strict`.** Pages are rendered on the server, and a `Strict`
  cookie is missing when a visitor arrives from another site, such as Spotify's login. Every change is a
  POST request, for which `Lax` protects as well.
- **`/me` no longer returns the Spotify tokens** nor `expiresIn`, `lastTimestamp` and `lastImport`. The
  original sent all of these to anyone with a public link.
- `/spotify/top/*` leaves out `trackIds`, which the original only used to compute `differents`. Artist stats
  leave out the `artist` field of `bestPeriod`, which held parts of a date.
- When Spotify asks for a pause of more than a minute, requests of the same kind fail at once until it is over,
  instead of waiting. Imports do wait. Other kinds, such as logins during an import, go on: Spotify counts
  groups of requests separately, but does not publish which. The login page shows how long to wait.
- If albums or artists cannot be fetched because of such a pause, new plays are stored without them. They are
  fetched after the pause.
- Spotify is asked for new plays every 5 minutes instead of 2, which uses less of its quota. It remembers the
  last 50 plays, so none are missed.
- A failed poll is not repeated ten times. The next round covers the same time again.
- An import from a running MongoDB has no files, so it cannot be retried: start it again.
- Pages start with "This month". The original started with "Today".
- A login lasts 30 days instead of one hour, also when the browser is closed, and is renewed while the app is
  used. After 90 days one has to log in again, unless `COOKIE_VALIDITY_MS` is longer. "Log out everywhere" in
  the settings ends all logins of a user: each session holds the `session_version` of its user.
- When a login fails or is cancelled at Spotify, the login page says so. The original showed an error as JSON.
- A play that Spotify reports twice in one answer is stored once. The original deleted the second one at its
  next start.
- The repair at the start uses the Spotify login of any user that works, admins first.
- An import of account data skips names that Spotify refuses to search for, unless it refuses many in a row.
- Open pages show newer plays when someone comes back to them, and every ten minutes, while they are scrolled
  to the top.
- The Docker image uses the memory allocator jemalloc, set by `LD_PRELOAD` and `MALLOC_CONF`. The default one
  kept about 130 MB after many requests, jemalloc keeps about 20 MB.
- The log has the original's messages about each round of polling, but counts new plays instead of stored
  tracks, albums and artists. Imports write their progress every ten seconds, not for every track.
- The release check looks at this repository instead of the original. It finds nothing while the repository is
  private. Every release has to raise `version` in `Cargo.toml` to the name of its tag, and update `Cargo.lock`.

Still as in the original:

- An admin can delete their own account even if they are the last admin.

## Phase 4 result

| Part | Where (`app/src/`) |
|---|---|
| Routes, page guards | `app.rs` |
| State of the browser: user, interval, imports, messages, shortcuts | `state/` |
| Controls that MUI provided: select, dialog, popover, checkbox, tooltip, icons | `ui/` |
| Bar, line and stacked charts as SVG, computed like Recharts | `charts/` |
| Shared components | `components/` |
| Pages | `pages/` |
| All styles, from the 80 CSS modules, `App.css` and `index.css` | `../style/main.css` |

Checked on 2026-12-22:

- [x] All 101 tests pass in one run: 47 unit tests of the app, 4 of `shared`, and 50 that need the databases
- [x] `cargo leptos build --release` works. The browser checks were repeated with it, except the MongoDB import,
      dark mode and some of the pages. The WASM file is 3.1 MB (1.1 MB with gzip), and contains no server crates,
      SQL or names of secret settings
- [x] Formatting, and Clippy for both targets
- [x] Every page compared with the **original client** on the same demo data, by subtracting screenshots:
      1440 px wide in light and dark mode, and 420 px wide in light mode. Also 17 menus, dialogs and chart
      tooltips
- [x] In a real browser: public links, uploads of a good and a broken file, cleaning up a failed import,
      blacklist, infinite scroll, sharing, logout. Spotify could not be reached in these tests
- [x] The MongoDB form imported a demo database with 3 accounts and 76,672 plays. The input was empty right
      after sending, and the connection string was in neither the browser's storage nor the address

**MongoDB form.** The connection string is a password input outside any `<form>`, so browsers do not offer to
save it. No signal holds it: it is read when the button is pressed, and the input is emptied before the request
is sent. Only admins see the form. The backup file, the other way, uses the same form as the Spotify exports.

**Compiler limit.** The release build for the browser needs `recursion_limit = "256"`, because the types of
nested views get very deep. The debug build does not show this error.

**Pages and JSON at the same address.** `/artist/:id` and `/album/:id` give the page to requests that prefer
`text/html`, and the JSON to all others (`server/negotiation.rs`). The answers carry `Vary: accept`.

Differences from the original on purpose:

- Dialogs and menus are native `<dialog>` elements. There are no ripples, closing animations or growing bars.
- The search in dark mode has no white boxes, and links in dark mode are light instead of dark blue.
- Search results are in alphabetical order. The original had no order.
- "Share this page" copies the page with its interval and the public token.
- Account ids are UUIDs, which are longer and wrap in narrow windows.
- `ApiEndpointSetToFronted` is dropped.
- When several artists have the same count, "Best artists for hour of day" can stack them in another order.

## Phase 5 result

| File | Content |
|---|---|
| `Dockerfile` | Builds with `cargo leptos build --release` and `SQLX_OFFLINE=true`, then copies the program and `site/` (which includes `public/static`) into `debian:bookworm-slim`. Runs as user 10001, not root. 193 MB |
| `.dockerignore` | Lets only the sources into the build, never `.env` |
| `docker-compose.yml` | The app and `postgres:18`, both with health checks, and the volumes `db` and `imports` |
| `.env.example` | Every setting, with its default |
| `app/src/server/routes/health.rs` | New: `GET /health` answers `{"status":"ok","version":"<version>"}`, or 503 without the database. Not in the access log. `your_spotify healthcheck` asks it from inside the container |

Checked on 2026-12-22 with `docker compose` on empty volumes:

- [x] The image builds, and both containers become healthy within 10 seconds. Both migrations ran by themselves
- [x] `/health`, the version, login page, assets and `/metrics` answer. The login link leads to Spotify with
      `<PUBLIC_URL>/oauth/spotify/callback`
- [x] The logs contain no errors, no color codes and none of the passwords. The version check reached GitHub over
      HTTPS, so the certificates work
- [x] Step 5 and 6 of the switch-over below, with an invented old database: 2 accounts and 2,101 plays imported
- [x] Data and uploaded files survive `docker compose down` and `up`. `docker stop` ends the app in under a second
- [x] With the database stopped, the app reports 503, and recovers by itself when the database is back
- [x] The database password may contain special characters, because it is not part of an address
- [x] All 102 tests pass, one of them new for `/health`. Clippy passes for both targets, and formatting

Not checked: a login with a real Spotify account, and HTTPS behind a reverse proxy.

## Deployment guide

You need Docker with Compose, and a Spotify application from the
[dashboard](https://developer.spotify.com/dashboard). All commands run in the main folder.

### New installation

1. Copy `.env.example` to `.env`. Fill in `PUBLIC_URL`, `SPOTIFY_PUBLIC`, `SPOTIFY_SECRET` and
   `POSTGRES_PASSWORD`. The file explains every variable.
2. In the Spotify dashboard, add the redirect URI `<PUBLIC_URL>/oauth/spotify/callback`. Spotify accepts only
   `https://` addresses, except for `http://127.0.0.1:<port>`. `localhost` is not allowed.
3. Run `docker compose up -d --build`. The first build takes several minutes. The app creates its tables itself.
4. Open `PUBLIC_URL` and log in. **The first account becomes the admin**, so log in before sharing the address.

`docker compose ps` shows `healthy` when the app works, and `docker compose logs app` shows its log.

### Switching over from the original containers

The old database is only read, so you can go back at any time. It must be at version 1.20.1: if yours is
older, update the old containers and start them once.

1. Stop the old server and client, but keep MongoDB running. In the old folder:
   `docker compose stop server web` (the service names of the original's example file).
2. In the Spotify dashboard, **add** `<PUBLIC_URL>/oauth/spotify/callback`. Keep the old redirect URI until you
   are happy with the new app.
3. Fill in `.env` with the **same** `SPOTIFY_PUBLIC` and `SPOTIFY_SECRET` as before. The Spotify access of the
   imported accounts belongs to that Spotify application. `PUBLIC_URL` replaces `API_ENDPOINT` and
   `CLIENT_ENDPOINT`, and `POSTGRES_PASSWORD` is new.
4. Run `docker compose up -d --build`, open `PUBLIC_URL` and log in with the account that should be the admin.
5. Make a backup of the old database. `mongo` is the name of the old MongoDB container, see `docker ps`. If your
   database has a login, add `--username`, `--password` and `--authenticationDatabase admin`.
   `docker exec mongo mongodump --db your_spotify --gzip --archive=/tmp/ys_backup.archive`, then
   `docker cp mongo:/tmp/ys_backup.archive .`
6. In the app, open Settings, then Account. Under "Import data", choose "MongoDB", then "Backup file", and select
   the file. It may have up to 1 GB, but a proxy can allow less: Cloudflare allows 100 MB in its free plan. The backup
   contains Spotify tokens, so keep it private.

   Or connect without a backup. In place of step 5, let the new app reach the old database:
   `docker network connect your-spotify-rust_default mongo`. Then choose "Running database" and enter
   `mongodb://mongo:27017/your_spotify`, with `user:password@` before the host if your database has a login.
   The connection string is not stored.

   An account whose Spotify user ID is not known here stops the import, until you choose under "Unknown accounts"
   where it goes. If the old app had several users, choose "Add as new accounts": they log in later. If it was only
   you, choose "Put into my account".
7. When the import shows "Success", compare a few numbers with the old app. All accounts, settings, history
   and public links are there, and the other users just log in as before. Importing again is safe: it only
   adds what is missing.
   If your history landed in a second account, merge it into yours under Settings, Admin.
8. If you connected the old database, disconnect it with
   `docker network disconnect your-spotify-rust_default mongo`. Then stop it with `docker stop mongo`.
   Delete its data only when you no longer want to go back.

Other programs that used the REST API need the new address: the routes are at `<PUBLIC_URL>/...`, without the
old server's port.

### Running it

- **HTTPS:** put a reverse proxy in front, set `PUBLIC_URL` to the `https://` address, and set
  `HOST_PORT=127.0.0.1:3000` so that only this computer reaches the port directly. Allow large requests in the
  proxy, because the Spotify exports are uploaded through it.
  Pages ask proxies not to change them (`Cache-Control: no-transform`). If pages never finish loading, turn off
  whatever rewrites scripts, such as Rocket Loader in Cloudflare.
- **Update:** get the new sources, then `docker compose up -d --build`. Changes to the database run at the start.
- **Backup:** `docker compose exec -T db pg_dump -U your_spotify -Fc -f /tmp/backup.dump your_spotify`, then
  `docker compose cp db:/tmp/backup.dump .`. The file contains Spotify tokens, so keep it private.
- **Monitoring:** `GET /health` answers 200, or 503 if the database does not answer. `/metrics` is for
  Prometheus and needs `PROMETHEUS_USERNAME` and `PROMETHEUS_PASSWORD`.
- **Volumes:** `db` holds the database, `imports` the uploaded files. `docker compose down` keeps both, and
  `docker compose down -v` **deletes** them.

## Database: 9 collections

The schema is `migrations/0001_schema.sql`. MongoDB adds an `_id` index to every collection.

| Status | Collection (`schemas/`) | Indexes in the source | Tables | Notes |
|---|---|---|---|---|
| [x] | `User` (`user.ts`) | `spotifyId` unique, `publicToken` | `users`, `user_blacklisted_artists` | Settings become columns. `tracks` (array of play ids) duplicates `Infos.owner` and is dropped. Holds Spotify tokens |
| [x] | `Infos` (`info.ts`) | `id`, `albumId`, `primaryArtistId`, `played_at` | `plays` | One row per listen, unique on user, track and time. `blacklistedBy` only ever holds `"artist"`, so a boolean |
| [x] | `Track` (`track.ts`) | `id` unique, `album`, `artists` | `tracks`, `track_artists` | Artist order matters: position 0 is the primary artist |
| [x] | `Album` (`album.ts`) | `id` unique, `artists` | `albums`, `album_artists` | `release_date` is text with year, month or day precision |
| [x] | `Artist` (`artist.ts`) | `id` unique | `artists` | Images and external URLs as JSONB, genres as `text[]` |
| [x] | `ImporterState` (`import.ts`) | none | `import_jobs` | Status: progress, success, failure, failure-removed. Metadata is the uploaded file paths |
| [x] | `GlobalPreference` (`globalPreference.ts`) | none | `global_preferences` | Single row: `allowRegistrations`, `allowAffinity` |
| [x] | `PrivateData` (`privateData.ts`) | none | `private_data` | Single row: JWT signing key. Secret |
| [x] | `Migration` (`migration.ts`) | none | none | Replaced by the `sqlx` migrations table |

Relations (none are enforced by MongoDB):

- `plays` to `users`, `tracks`, `albums` and primary `artists`, many to one
- `tracks` to `albums`, many to one; `tracks` to `artists` and `albums` to `artists`, many to many
- `import_jobs` to `users`, many to one

Only references to `users` are foreign keys. The source stores plays before their track is known and
repairs the gaps later (`fixMissingTrackData`), so references to tracks, albums and artists are not
enforced. Statistics skip what is not stored yet, as before; `repair` finds the gaps.

### Source migrations (10)

All ten are changes to old MongoDB documents. None is ported one to one: the new schema starts at
their end state, and the data import expects a database already migrated to 1.20.1.

`add_global_preferences`, `add_nb_elements`, `add_best_metric_type`, `spotify_auth`, `admins`,
`darkmode`, `fix_first_listened_at`, `create_private_data`, `add_metadata_to_infos`,
`add_language_to_user`

### Query modules (`apps/server/src/database/queries/`)

| Status | Source | Contents | Rust module (`app/src/server/db/`) |
|---|---|---|---|
| [x] | `user.ts` | Users, tokens, settings, history, duplicates, orphan cleanup | `users`, `plays`, `repair` |
| [x] | `stats.ts`, `statsTools.ts` | 13 statistics queries, time bucketing | `stats` |
| [x] | `collaborative.ts` | Affinity for songs, albums, artists (average or minima) | `affinity` |
| [x] | `artist.ts` | Search, first and last listen, best period, totals, hours | `catalog`, `listening` |
| [x] | `album.ts` | Search, first and last listen, songs | `catalog`, `listening` |
| [x] | `track.ts` | Search, counts, history, blacklist updates | `catalog`, `listening`, `users` |
| [x] | `importer.ts` | Import job state | `import_jobs` |
| [x] | `global.ts`, `privateData.ts` | Preferences, JWT key | `instance` |
| [x] | `tools.ts` | Finds missing tracks, albums and artists | `repair` |
| dropped | `meta.ts` | MongoDB version and compatibility level | none |

## Backend: 59 routes

Guards: **user** = session cookie; **guest** = session cookie or `?token=` public link;
**admin** = user with the admin flag; **affinity** = the global affinity preference is on.
Kind: `fn` = Leptos server function; `axum` = plain route; `fn + axum` = both, over one shared function.

### Core and accounts (`routes/index.ts`)

| Status | Route | Guard | Kind | Rust module (`app/src/`) |
|---|---|---|---|---|
| [x] | `GET /` | none | dropped | The UI is served here |
| [x] | `POST /logout` | none | fn | `api/account` |
| [x] | `GET /me` | optional guest | fn + axum | `api/account` |
| [x] | `POST /settings` | user | fn | `api/account` |
| [x] | `PUT /rename` | user | fn | `api/account` |
| [x] | `POST /generate-public-token` | user | fn | `api/account` |
| [x] | `POST /delete-public-token` | user | fn | `api/account` |
| [x] | `GET /accounts` | guest | fn + axum | `api/admin` |
| [x] | `PUT /admin/:id` | user, admin | fn | `api/admin` |
| [x] | `DELETE /account/:id` | user, admin | fn | `api/admin` |
| [x] | `GET /version` | none | fn | `api/admin` |

### OAuth (`routes/oauth.ts`)

| Status | Route | Guard | Kind | Rust module |
|---|---|---|---|---|
| [x] | `GET /oauth/spotify` | none | axum | `server/routes/oauth` |
| [x] | `GET /oauth/spotify/callback` | state cookie | axum | `server/routes/oauth` |
| [x] | `GET /oauth/spotify/me` | user | fn | `api/account` |

### History and statistics (`routes/spotify.ts`)

| Status | Route | Guard | Kind | Rust module |
|---|---|---|---|---|
| [x] | `POST /spotify/play` | user | fn | `api/playback` |
| [x] | `GET /spotify/gethistory` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/listened_to` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/most_listened` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/most_listened_artist` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/songs_per` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/time_per` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/album_date_ratio` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/feat_ratio` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/different_artists_per` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/time_per_hour_of_day` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/best_artists_per` | guest | fn + axum | `api/stats` |
| [x] | `GET /spotify/top/songs` | guest | fn + axum | `api/tops` |
| [x] | `GET /spotify/top/artists` | guest | fn + axum | `api/tops` |
| [x] | `GET /spotify/top/albums` | guest | fn + axum | `api/tops` |
| [x] | `GET /spotify/top/hour-repartition/songs` | guest | fn + axum | `api/tops` |
| [x] | `GET /spotify/top/hour-repartition/albums` | guest | fn + axum | `api/tops` |
| [x] | `GET /spotify/top/hour-repartition/artists` | guest | fn + axum | `api/tops` |
| [x] | `GET /spotify/top/sessions` | guest | fn + axum | `api/tops` |
| [x] | `GET /spotify/collaborative/top/songs` | user, affinity | fn | `api/affinity` |
| [x] | `GET /spotify/collaborative/top/albums` | user, affinity | fn | `api/affinity` |
| [x] | `GET /spotify/collaborative/top/artists` | user, affinity | fn | `api/affinity` |
| [x] | `GET /spotify/playlists` | user | fn | `api/playlists` |
| [x] | `POST /spotify/playlist/create` | user | fn | `api/playlists` |

### Catalog, search, imports, preferences, metrics

| Status | Route | Guard | Kind | Rust module |
|---|---|---|---|---|
| [x] | `GET /artist/:ids` | guest | fn + axum | `api/catalog` |
| [x] | `GET /artist/:id/stats` | guest | fn + axum | `api/catalog` |
| [x] | `GET /artist/:id/rank` | guest | fn + axum | `api/catalog` |
| [x] | `GET /artist/search/:query` | guest | fn + axum | `api/catalog` |
| [x] | `POST /artist/blacklist/:id` | user | fn | `api/account` |
| [x] | `POST /artist/unblacklist/:id` | user | fn | `api/account` |
| [x] | `GET /album/:ids` | guest | fn + axum | `api/catalog` |
| [x] | `GET /album/:id/stats` | guest | fn + axum | `api/catalog` |
| [x] | `GET /album/:id/rank` | guest | fn + axum | `api/catalog` |
| [x] | `GET /track/:ids` | guest | fn + axum | `api/catalog` |
| [x] | `GET /track/:id/stats` | guest | fn + axum | `api/catalog` |
| [x] | `GET /track/:id/rank` | guest | fn + axum | `api/catalog` |
| [x] | `GET /search/:query` | guest | fn + axum | `api/catalog` |
| [x] | `POST /import/privacy` | user, no running import | axum | `server/routes/import` (multipart, 50 files of 20 MB) |
| [x] | `POST /import/full-privacy` | user, no running import | axum | `server/routes/import` (same limits) |
| [x] | `POST /import/retry` | user, no running import | fn | `api/imports` |
| [x] | `DELETE /import/clean/:id` | user | fn | `api/imports` |
| [x] | `GET /imports` | user | fn | `api/imports` |
| [x] | `GET /global/preferences` | none | fn + axum | `api/admin` |
| [x] | `POST /global/preferences` | user, admin | fn | `api/admin` |
| [x] | `GET /metrics` | HTTP basic auth | axum | `server/routes/metrics` (Prometheus) |

`/static` (the image used in link previews) is also served, from `public/static`.

### Middleware

| Status | Source | Rust module (`app/src/server/`) |
|---|---|---|
| [x] | `logged`, `isLoggedOrGuest`, `optionalLoggedOrGuest`, `admin`, `affinityAllowed`, `notAlreadyImporting` | `auth` |
| [x] | `validate` (Zod) | `shared`, with `validator` |
| [x] | `measureRequestDuration` | `metrics` |
| [x] | CORS, CSP, `nosniff`, access log that masks the OAuth `code` | `http` |
| dropped | `optionalLogged` (unused) | none |

### Background work and startup

| Status | Job | Source | Behavior | Rust module (`app/src/server/`) |
|---|---|---|---|---|
| [x] | Listening poller | `spotify/looper.ts` | Every 120 s, each user in turn: recently played since the last run minus 2 h; skips the same track within 30 s | `jobs/poller` |
| [x] | History import | `tools/importers/` | In-process, one per user; two formats; skips listens under 30 s; duplicates within 60 s; resumable | `jobs/import` |
| [x] | MongoDB import | new, not in the source | Admin only; copies users, catalog, plays and settings from an old instance; can be run again. From a backup file or a running database | `mongo_source`, `mongo_archive`, `mongo_import`, `jobs/import_mongo` |
| [x] | Interrupted imports | `fixRunningImportsAtStart` | Marks running imports as failed at boot | `jobs/startup` |
| dropped | Blacklist consistency | `checkBlacklistConsistency` | Removes empty arrays; not needed with a boolean | dropped in Phase 2 |
| [x] | Data repair | `tools/database.ts` | With migrations: refetches missing tracks, albums, artists; deletes duplicates within 30 s | `jobs/startup` |

### External services

There are **no incoming webhooks**.

| Status | Service | Source | Rust module (`app/src/server/`) |
|---|---|---|---|
| [x] | Spotify accounts (authorize, token, refresh) | `tools/oauth/` | `spotify`, `routes/oauth` |
| [x] | Spotify Web API: profile, recently played, play, playlists, tracks, albums, artists, search | `tools/apis/spotifyApi.ts` | `spotify`, `spotify/ingest` |
| [x] | Shared request queue: one at a time, two priorities, waits on HTTP 429 | `tools/apis/queueHttpClient.ts` | `spotify/queue` |
| [x] | GitHub releases of this repository (originally `yooooomi/your_spotify`), for the update notice | `tools/apis/githubApi.ts` | `github` |

### Configuration

| Variable | Here |
|---|---|
| `SPOTIFY_PUBLIC`, `SPOTIFY_SECRET`, `TIMEZONE`, `LOG_LEVEL`, `COOKIE_VALIDITY_MS`, `MAX_IMPORT_CACHE_SIZE`, `PROMETHEUS_USERNAME`, `PROMETHEUS_PASSWORD`, `FRAME_ANCESTORS`, `PORT`, `OFFLINE_DEV_ID` | Same as in the original, but `COOKIE_VALIDITY_MS` is `30d` unless it is set |
| `API_ENDPOINT`, `CLIENT_ENDPOINT` | Replaced by `PUBLIC_URL`, because UI and server share an origin. Without a path. The redirect URL in the Spotify dashboard must become `<PUBLIC_URL>/oauth/spotify/callback` |
| `MONGO_ENDPOINT` | Replaced by `DATABASE_URL`. The MongoDB import takes a backup file or a connection string from the form |
| `IMPORT_DIR` | New. Folder for uploaded import files, default `./data/imports` |
| `MONGO_NO_ADMIN_RIGHTS`, `NODE_ENV` | Dropped |
| `CORS` | Keep, for the REST routes. Default: only `PUBLIC_URL` |

## Frontend

### Routes (19)

| Status | Path | Access | Page |
|---|---|---|---|
| [x] | `/` | private | Home |
| [x] | `/sessions` | private | LongestSessions |
| [x] | `/all` | private | AllStats |
| [x] | `/top/songs`, `/top/albums`, `/top/artists` | private | Tops |
| [x] | `/collaborative/affinity` | private | Affinity |
| [x] | `/collaborative/top/songs/:mode`, `/collaborative/top/albums/:mode`, `/collaborative/top/artists/:mode` | private | Affinity results |
| [x] | `/artist/:id`, `/album/:id`, `/song/:id` | private | ArtistStats, AlbumStats, TrackStats |
| [x] | `/settings/*` | private | Settings: `account`, `statistics`, `admin` |
| [x] | `/benchmarks` | private | Benchmarks |
| [x] | `/login`, `/logout` | open | Login, Logout |
| [x] | `/registrations-disabled` | open | RegistrationsDisabled |
| dropped | `/oauth/spotify` | open | ApiEndpointSetToFronted: one origin makes this mistake impossible |

### Client state

| Status | Store | Holds | Rust module (`app/src/state/`) |
|---|---|---|---|
| [x] | Redux `user` | Session user, loaded flag, selected interval, public token | `session`, `interval` |
| [x] | Redux `admin` | Accounts | `people` |
| [x] | Redux `settings` | Global preferences, version, update flag | `session` |
| [x] | Redux `import` | Import jobs | `imports` |
| [x] | Redux `playlist` | Playlists, playlist dialog context | `playlists` |
| [x] | Redux `message` | Snackbar message | `messages` |
| [x] | `LayoutContext`, `SelectableContext`, `ShortcutsContext` | Drawer, track selection, keyboard shortcuts | `components/layout`, `components/selection`, `shortcuts` |
| [x] | `localStorage` `remember-me` | Automatic login redirect | `session` |
| [x] | URL query | Interval (`g` prefix) and `token` in share links | `interval`, `session` |

### Client services (46 files in `src/services`)

| Status | Source | Rust module |
|---|---|---|
| [x] | `apis/api.ts` | Replaced by server functions |
| [x] | `types.ts`, `redux/modules/*/types.ts` | `shared` |
| [x] | `intervals.ts`, `date.ts`, `stats.ts`, `chart.tsx`, `colors.ts`, `track.ts`, `user.ts`, `tools.ts` | `state/interval`, `ui/dates`, `numbers`, `charts/periods`, `charts/colors` |
| [x] | `hooks/*`, `pointer.ts`, `html.ts`, `storage.ts`, `shortcuts.tsx`, `theme.ts` | `ui/observe`, `ui/fetch`, `ui/storage`, `components/endless`, `state/shortcuts`, `state/session` |
| [x] | `redux/*` | `app/src/state/` |

### Styling

There is **no Tailwind**. Styles are 80 CSS modules, `App.css` and `index.css` with light and dark
variables; those can be reused. Three libraries draw the rest and have no Rust version, so their
look has to be rebuilt:

- **MUI**: buttons, dialogs, drawer, popovers, selects, tabs, checkboxes, tooltips, snackbar,
  skeletons, spinners, date picker and icons
- **Recharts**: bar, line and stacked bar charts with tooltips (planned as SVG in Leptos)
- **react-infinite-scroll-component**: four paginated lists

This is the largest risk in Phase 4. "Visually identical" applies to the reused CSS; rebuilt MUI
and Recharts parts are matched by side-by-side comparison.

### Shared components

| Status | TypeScript file | CSS module | Rust module (`app/src/`) |
|---|---|---|---|
| [x] | `AddToPlaylist/AddToPlaylist.tsx` | - | `components/playlist_dialog` |
| [x] | `BackgroundCard/BackgroundCard.tsx` | yes | `pages/items` |
| [x] | `BlacklistArtistDialog/BlacklistArtistDialog.tsx` | - | `components/blacklist_dialog` |
| [x] | `ButtonsHeader/ButtonsHeader.tsx` | yes | `pages/settings/mod` |
| [x] | `Card/Card.tsx` | - | `components/card` |
| [x] | `ChartCard/ChartCard.tsx` | yes | `components/card` |
| [x] | `CheckboxWithText/CheckboxWithText.tsx` | yes | `ui/choices` |
| [x] | `Dialog/Dialog.tsx` | - | `ui/modal` |
| [x] | `FullscreenCentered/FullscreenCentered.tsx` | yes | `components/two_lines` |
| [x] | `Grid/Grid.tsx` | yes | `style/main.css`: a CSS grid |
| [x] | `Header/Header.tsx` | yes | `components/header` |
| [x] | `History/History.tsx` | - | `components/history` |
| [x] | `History/Track/Track.tsx` | yes | `components/track_rows` |
| [x] | `History/Track/TrackHeader.tsx` | yes | `components/track_rows` |
| [x] | `History/Track/TrackSelectionPopup.tsx` | yes | `components/selection` |
| [x] | `IdealImage/IdealImage.tsx` | yes | `ui/images` |
| [x] | `ImageTwoLines/ImageTwoLines.tsx` | yes | `components/two_lines` |
| [x] | `ImplementedCards/ArtistsListened/ArtistsListened.tsx` | - | `components/stat_cards` |
| [x] | `ImplementedCards/BestArtist/BestArtist.tsx` | yes | `components/stat_cards` |
| [x] | `ImplementedCards/BestSong/BestSong.tsx` | yes | `components/stat_cards` |
| [x] | `ImplementedCards/SongsListened/SongsListened.tsx` | - | `components/stat_cards` |
| [x] | `ImplementedCards/TimeListened/TimeListened.tsx` | - | `components/stat_cards` |
| [x] | `ImplementedCharts/ArtistListeningRepartition/ArtistListeningRepartition.tsx` | - | `components/stat_charts` |
| [x] | `ImplementedCharts/AverageAlbumReleaseDate/AverageAlbumReleaseDate.tsx` | - | `components/stat_charts` |
| [x] | `ImplementedCharts/AverageNumberArtistPer/AverageNumberArtistPer.tsx` | - | `components/stat_charts` |
| [x] | `ImplementedCharts/BestArtistsBar/BestArtistsBar.tsx` | - | `components/stat_charts` |
| [x] | `ImplementedCharts/BestOfHour/BestOfHour.tsx` | - | `components/stat_charts` |
| [x] | `ImplementedCharts/DifferentArtistListenedPer/DifferentArtistsListenedPer.tsx` | - | `components/stat_charts` |
| [x] | `ImplementedCharts/ListeningRepartition/ListeningRepartition.tsx` | - | `components/stat_charts` |
| [x] | `ImplementedCharts/LoadingImplementedChart/LoadingImplementedChart.tsx` | - | `components/stat_charts` |
| [x] | `ImplementedCharts/SongsListenedPer/SongsListenedPer.tsx` | - | `components/stat_charts` |
| [x] | `ImplementedCharts/TimeListenedPer/TimeListenedPer.tsx` | - | `components/stat_charts` |
| [x] | `InlineAlbum/InlineAlbum.tsx` | yes | `components/links` |
| [x] | `InlineArtist/InlineArtist.tsx` | yes | `components/links` |
| [x] | `InlineTrack/InlineTrack.tsx` | yes | `components/links` |
| [x] | `IntervalSelector/IntervalSelector.tsx` | yes | `components/interval_selector` |
| [x] | `IntervalSelector/RangePicker/RangePicker.tsx` | yes | `components/range_picker` |
| [x] | `Layout/Layout.tsx` | yes | `components/layout` |
| [x] | `Layout/Sider/Sider.tsx` | yes | `components/sider` |
| [x] | `Layout/Sider/SiderCategory/SiderCategory.tsx` | yes | `components/sider` |
| [x] | `Layout/Sider/SiderTitle/SiderTitle.tsx` | yes | `components/sider` |
| [x] | `Layout/Sider/types.tsx` | yes | `components/sider` |
| [x] | `Layout/Sider/useLinks.tsx` | yes | `components/sider` |
| [x] | `Loader/Loader.tsx` | yes | `ui/loading` |
| [x] | `LoadingButton/LoadingButton.tsx` | yes | `ui/loading` |
| [x] | `LongClickableTrack/LongClickableTrack.tsx` | - | `components/track_menu` |
| [x] | `Masonry/Masonry.tsx` | yes | `style/main.css` |
| [x] | `MenuTitle/MenuTitle.tsx` | yes | `style/main.css` |
| [x] | `Message/Message.tsx` | yes | `components/message` |
| [x] | `PlayButton/PlayButton.tsx` | yes | `components/play_button` |
| [x] | `PlaylistDialog/CountChooser/CountChooser.tsx` | yes | `components/playlist_dialog` |
| [x] | `PlaylistDialog/PlaylistDialog.tsx` | yes | `components/playlist_dialog` |
| [x] | `PrivateRoute/PrivateRoute.tsx` | - | `app` |
| [x] | `RightClickable/RightClickable.tsx` | - | `components/selection` |
| [x] | `Selectable/Selectable.context.tsx` | yes | `components/selection` |
| [x] | `SiderSearch/SiderSearch.tsx` | yes | `components/search` |
| [x] | `SiderSearch/searchPaper/searchPaper.tsx` | yes | `components/search` |
| [x] | `SiderSearch/searchPaper/section/section.tsx` | yes | `components/search` |
| [x] | `SimpleDialogContent/SimpleDialogContent.tsx` | yes | `components/blacklist_dialog` |
| [x] | `TabPanel/TabPanel.tsx` | - | `components/playlist_dialog` |
| [x] | `Text/Text.tsx` | yes | `ui/text` |
| [x] | `ThreePoints/ThreePoints.tsx` | yes | `components/more_menu` |
| [x] | `TitleCard/TitleCard.tsx` | yes | `components/card` |
| [x] | `Tooltip/Tooltip.tsx` | yes | `charts/view` |
| [x] | `TrackOptions/TrackOptions.tsx` | yes | `components/track_menu` |
| [x] | `TrackOptionsContent/TrackOptionsContent.tsx` | - | `components/track_menu` |
| [x] | `Wrapper/Wrapper.tsx` | - | `app` |
| [x] | `autoHeight/autoHeight.tsx` | - | `ui/observe` |
| [x] | `charts/Bar/Bar.tsx` | - | `charts` |
| [x] | `charts/Line/Line.tsx` | - | `charts` |
| [x] | `charts/StackedBar/StackedBar.tsx` | - | `charts` |
| [x] | `iTooltip/iTooltip.tsx` | yes | `ui/hint` |
| [x] | `shortcut/shortcut.tsx` | yes | `components/search` |
| [x] | `ui/MenuItem/MenuItem.tsx` | yes | `style/main.css` |

### Pages and their components

| Status | TypeScript file | CSS module | Rust module (`app/src/`) |
|---|---|---|---|
| [x] | `Account/Login/Login.tsx` | - | `pages/account` |
| [x] | `AlbumStats/AlbumRank/AlbumRank.tsx` | yes | `pages/items` |
| [x] | `AlbumStats/AlbumStats.tsx` | yes | `pages/items` |
| [x] | `AlbumStats/AlbumStatsWrapper.tsx` | yes | `pages/items` |
| [x] | `AllStats/AllStats.tsx` | yes | `pages/dashboard` |
| [x] | `ArtistStats/ArtistContextMenu/ArtistContextMenu.tsx` | - | `pages/items` |
| [x] | `ArtistStats/ArtistRank/ArtistRank.tsx` | yes | `pages/items` |
| [x] | `ArtistStats/ArtistStats.tsx` | yes | `pages/items` |
| [x] | `ArtistStats/ArtistStatsWrapper.tsx` | yes | `pages/items` |
| [x] | `ArtistStats/DayRepartition/DayRepartition.tsx` | - | `pages/items` |
| [x] | `ArtistStats/FirstAndLast/FirstAndLast.tsx` | yes | `pages/items` |
| [x] | `ArtistStats/mostListenedTracksContextMenuButton/mostListenedTracksContextMenuButton.tsx` | - | `pages/items` |
| [x] | `Benchmarks/Benchmarks.tsx` | - | `pages/benchmarks` |
| [x] | `Collaborative/Affinity/Affinity.tsx` | yes | `pages/affinity` |
| [x] | `Collaborative/Affinity/Albums/Albums.tsx` | yes | `pages/affinity` |
| [x] | `Collaborative/Affinity/Artists/Artists.tsx` | yes | `pages/affinity` |
| [x] | `Collaborative/Affinity/Songs/Songs.tsx` | yes | `pages/affinity` |
| dropped | `Error/ApiEndpointSetToFronted/ApiEndpointSetToFrontend.tsx` | - | none: one origin makes this mistake impossible |
| [x] | `Error/RegistrationsDisabled/RegistrationsDisabled.tsx` | - | `pages/account` |
| [x] | `Home/Home.tsx` | yes | `pages/dashboard` |
| [x] | `Logout/Logout.tsx` | - | `pages/account` |
| [x] | `LongestSessions/LongestSession/LongestSession.tsx` | yes | `pages/sessions` |
| [x] | `LongestSessions/LongestSessions.tsx` | yes | `pages/sessions` |
| [x] | `Settings/AccountInfos/AccountInfos.tsx` | yes | `pages/settings/account` |
| [x] | `Settings/AllowRegistration/AllowRegistration.tsx` | - | `pages/settings/admin` |
| [x] | `Settings/BlacklistArtist/BlacklistArtist.tsx` | yes | `pages/settings/statistics` |
| [x] | `Settings/DarkMode/DarkMode.tsx` | - | `pages/settings/account` |
| [x] | `Settings/DarkMode/DarkModeSwitch/DarkModeSwitch.tsx` | - | `pages/settings/account` |
| [x] | `Settings/DateFormat/DateFormat.tsx` | yes | `pages/settings/statistics` |
| [x] | `Settings/DeleteUser/DeleteUser.tsx` | yes | `pages/settings/admin` |
| [x] | `Settings/EnableAffinity/EnableAffinity.tsx` | - | `pages/settings/admin` |
| [x] | `Settings/Importer/FullPrivacy/FullPrivacy.tsx` | yes | `pages/settings/import` |
| [x] | `Settings/Importer/ImportHistory/ImportHistory.tsx` | yes | `pages/settings/import` |
| [x] | `Settings/Importer/Importer.tsx` | yes | `pages/settings/import` |
| [x] | `Settings/Importer/Privacy/Privacy.tsx` | yes | `pages/settings/import` |
| [x] | `Settings/PublicToken/PublicToken.tsx` | yes | `pages/settings/account` |
| [x] | `Settings/RelogToSpotify/RelogToSpotify.tsx` | - | `pages/settings/account` |
| [x] | `Settings/SetAdmin/SetAdmin.tsx` | - | `pages/settings/admin` |
| [x] | `Settings/SettingLine/SettingLine.tsx` | yes | `pages/settings/mod` |
| [x] | `Settings/Settings.tsx` | yes | `pages/settings/mod` |
| [x] | `Settings/SpotifyAccountInfos/SpotifyAccountInfos.tsx` | - | `pages/settings/account` |
| [x] | `Settings/StatMeasurement/StatMeasurement.tsx` | yes | `pages/settings/statistics` |
| [x] | `Settings/Timezone/Timezone.tsx` | yes | `pages/settings/statistics` |
| [x] | `Tops/Albums/Album/Album.tsx` | yes | `pages/tops` |
| [x] | `Tops/Albums/Album/AlbumHeader.tsx` | yes | `pages/tops` |
| [x] | `Tops/Albums/Albums.tsx` | yes | `pages/tops` |
| [x] | `Tops/Artists/Artist/Artist.tsx` | yes | `pages/tops` |
| [x] | `Tops/Artists/Artist/ArtistHeader.tsx` | yes | `pages/tops` |
| [x] | `Tops/Artists/Artists.tsx` | yes | `pages/tops` |
| [x] | `Tops/Songs/Songs.tsx` | yes | `pages/tops` |
| [x] | `Tops/Songs/Track/Track.tsx` | yes | `components/track_rows` |
| [x] | `Tops/Songs/Track/TrackHeader.tsx` | yes | `components/track_rows` |
| [x] | `TrackStats/FirstAndLast/FirstAndLast.tsx` | yes | `pages/items` |
| [x] | `TrackStats/TrackRank/TrackRank.tsx` | yes | `pages/items` |
| [x] | `TrackStats/TrackStats.tsx` | yes | `pages/items` |
| [x] | `TrackStats/TrackStatsWrapper.tsx` | yes | `pages/items` |

## Behavior to preserve or fix

Preserve, because the numbers depend on it:

- Interval bounds are exclusive at both ends. Statistics group by the user's time zone, then
  `TIMEZONE`, then `Europe/Paris`.
- Weeks follow MongoDB `$week`: start on Sunday, numbered 0 to 53. PostgreSQL `week` is ISO, so
  this needs its own expression.
- Blacklisted plays are hidden from history and interval statistics, but counted in ranks and on
  artist, album and track pages.
- A listening session ends after a gap of more than 10 minutes.
- "Metric used" switches some rankings between play count and duration, not all of them.

Bugs found by reading the source. All fixes approved on 2026-12-22. A box is checked when the fix is in
the Rust code and tested.

- [x] After HTTP 429 the queue re-queues the request, then still reads the used response body, so
      the caller gets an error although a retry follows (`queueHttpClient.ts`).
- [x] Deleting a failed import looks the user up by the import id, finds none, and leaves the
      uploaded files on disk (`importers/importer.ts`, `cleanupImport`).
- [x] The database write lock is not released when a write throws, which blocks all later polls
      (`dbTools.ts`, `tools/database.ts`, `tools/user.ts`). A transaction replaces it: done in
      `plays::record_poll`.
- [x] Search text is used as a regular expression, so input such as `(((` causes a 500.
- [x] Imports do not apply the artist blacklist to new plays, unlike the poller.
      `plays::insert` now applies it for every caller.
- [x] Affinity divides by a user's play count, so a user with none in the interval causes an error.
- [x] Creating a playlist from affinity ignores the "affinity allowed" preference.
- [x] Metrics use the raw path as a label, so every artist or track id creates a new series.
- [x] A refresh token returned during a token refresh is discarded.
      `users::set_tokens` stores it, also when the visitor who caused the refresh has left.
- [x] Uploads go to `/tmp/imports`, so a recreated container cannot retry a failed import. Fix: `IMPORT_DIR`.
- [x] Found in Phase 3: an import drops a play if any other play, also of another track, came within the same
      minute in the same batch of the file. Only plays of the same track count as duplicates now.
- [x] Found in Phase 3: `/spotify/listened_to` is documented as the number of songs in the period, but returns
      only the first day. It now returns the whole period.
