Your Spotify: a self-hosted app that records what you listen to on Spotify and shows statistics about it. It was
ported from TypeScript, MongoDB and React to full-stack Rust. All five phases of the port are complete.

### Folders
- `app/`: Leptos + Axum server binary and WASM hydration library
- `shared/`: domain models, validation, enums and error types, compiled for `wasm32-unknown-unknown` and native targets
- `migrations/`: PostgreSQL schema for `sqlx::migrate!`. Never edit a migration that has been released; add a new one
- `public/`: static files
- `old/`: the original TypeScript app. Read-only reference: do not modify or delete anything in it
- `bup/`: private database backups with Spotify tokens. Never commit, upload or change them
- `MIGRATION.md`: decisions, differences from the original, where each part was ported to, and the deployment guide

### Architecture
- **UI:** `leptos` (SSR + hydration), `leptos_router`, `leptos_meta`. Styles are in `app/style/main.css`
- **Server:** `axum` + `tower-http` on `tokio`
- **Client/server bridge:** `#[server]` functions for the app itself; plain `axum` routes for the REST API, login, uploads,
  `/metrics` and `/health`
- **Database:** PostgreSQL through `sqlx` with compile-time checked queries
- **Packaging:** `Dockerfile` and `docker-compose.yml`

### Core Rules
1. **WASM boundary:** Keep database drivers (`sqlx`), secret keys and server-only crates behind `#[cfg(feature = "ssr")]`, so
   the WASM bundle compiles cleanly and leaks no server secrets.
2. **No unchecked panics:** Never use `.unwrap()` or `.expect()` in server handlers or WASM UI callbacks. Handle errors via
   `Result` and Leptos `ErrorBoundary` / `Transition`.
3. **Secrets:** Spotify tokens, JWT signing keys, MongoDB connection strings and uploaded MongoDB backups stay on the server.
   Never log them or send them to the client. The connection string is never stored, and a backup is deleted when its
   import succeeds.
4. **Keep `MIGRATION.md` current** when a decision or a documented behavior changes.

### Checks
```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --features app/ssr -- -D warnings
cargo clippy --workspace --lib --features app/hydrate --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace --features app/ssr   # needs DATABASE_URL (PostgreSQL) and MONGO_TEST_URL (MongoDB)
cargo sqlx prepare --workspace -- --features app/ssr   # after changing a query; commit `.sqlx/`
```
