# syntax=docker/dockerfile:1

FROM rust:1.100.1-bookworm AS builder
RUN rustup target add wasm32-unknown-unknown \
    && cargo install --locked cargo-leptos --version 0.3.11 \
    && rm -rf /usr/local/cargo/registry
WORKDIR /build
COPY . .
# Checks the SQL queries against `.sqlx/` instead of a database.
ENV SQLX_OFFLINE=true
# The cache keeps compiled dependencies between builds. It is not part of the
# image, so the results are copied out of it.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    cargo fetch --locked \
    && cargo leptos build --release \
    && mkdir /out \
    && cp target/release/app /out/your_spotify \
    && strip /out/your_spotify \
    && cp -r target/site /out/site

FROM debian:bookworm-slim
# Certificates for the HTTPS requests to Spotify and GitHub
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --user-group --no-create-home your_spotify \
    && install -d -o your_spotify -g your_spotify /data/imports
WORKDIR /app
COPY --from=builder /out/your_spotify ./
# Includes everything from `public/`, such as `public/static`.
COPY --from=builder /out/site ./site
ENV LEPTOS_OUTPUT_NAME=your_spotify \
    LEPTOS_SITE_ROOT=/app/site \
    LEPTOS_SITE_PKG_DIR=pkg \
    LEPTOS_SITE_ADDR=0.0.0.0:3000 \
    LEPTOS_ENV=PROD \
    IMPORT_DIR=/data/imports
USER your_spotify
VOLUME /data/imports
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=6s --start-period=60s --start-interval=2s \
    CMD ["/app/your_spotify", "healthcheck"]
CMD ["/app/your_spotify"]
