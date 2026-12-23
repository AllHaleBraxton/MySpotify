# MySpotify

A self-hosted app that records what you listen to on Spotify and shows statistics about it: your top songs, albums and
artists, listening times, and what you have in common with other accounts on the same server.
In December and January, **Wrapped** looks back at your year, from January to November.

This is a Rust port of [Your Spotify](https://github.com/Yooooomi/your_spotify) 1.20.1 by Yooooomi. It is one program with a
PostgreSQL database, instead of a separate server and client with MongoDB. The original source is in [`old/`](old).

## Installation

You need Docker with Compose, and an application in the [Spotify dashboard](https://developer.spotify.com/dashboard).

1. Copy `.env.example` to `.env` and fill in the four required values. The file explains every setting.
2. In the Spotify dashboard, add the redirect URI `<PUBLIC_URL>/oauth/spotify/callback`. Spotify requires `https://`,
   except for addresses like `http://127.0.0.1:3000`. `localhost` is not allowed.
3. Start it. The first build takes several minutes:

   ```sh
   docker compose up -d --build
   ```

4. Open `PUBLIC_URL` and log in. **The first account becomes the admin.**

## Importing your history

Under Settings, then Account, you can import:

- the account data or the extended streaming history that Spotify sends you on request
- everything from the original Your Spotify, from its running MongoDB database or a backup of it (admins only)

The [deployment guide](MIGRATION.md#deployment-guide) explains how to switch over from the original, and covers HTTPS, updates,
backups and monitoring.

## REST API

The original's public routes still work, with the same paths and answers. They are described in the
[original documentation](old/apps/server/README.md). `GET /health` tells whether the app and its database work.

## Development

The app uses [Leptos](https://leptos.dev), [Axum](https://github.com/tokio-rs/axum) and [SQLx](https://github.com/launchbadge/sqlx).
With Rust, [cargo-leptos](https://github.com/leptos-rs/cargo-leptos) and PostgreSQL installed, and the variables from
`.env.example` plus `DATABASE_URL` set, `cargo leptos watch` starts it at `http://127.0.0.1:3000`.

## License

[GPL-3.0](LICENSE), like the original.
