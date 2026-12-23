# syntax=docker/dockerfile:1

FROM rust:1.100.1-bookworm AS builder
ARG TARGETARCH
# The ready-made program, because compiling it takes several minutes
RUN rustup target add wasm32-unknown-unknown \
    && case "$TARGETARCH" in \
        amd64) arch=x86_64 sum=1c9cf0e1e3ffae6c8b58d29281d949dab560cea613b80d361f323f93071df7c8 ;; \
        arm64) arch=aarch64 sum=8aa36d841d69fb62fa00a3e0d8670a52dc16a9a94c2c6f96c545d889c49f18aa ;; \
        *) echo "no cargo-leptos for $TARGETARCH" >&2; exit 1 ;; \
    esac \
    && name="cargo-leptos-$arch-unknown-linux-gnu" \
    && curl -fsSL -o /tmp/tool.tar.gz \
        "https://github.com/leptos-rs/cargo-leptos/releases/download/v0.3.11/$name.tar.gz" \
    && echo "$sum  /tmp/tool.tar.gz" | sha256sum -c - \
    && tar xzf /tmp/tool.tar.gz -C /usr/local/cargo/bin --strip-components=1 "$name/cargo-leptos" \
    && rm /tmp/tool.tar.gz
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
# Certificates for the HTTPS requests to Spotify and GitHub, and a memory
# allocator that gives memory back after use
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libjemalloc2 \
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
    IMPORT_DIR=/data/imports \
    LD_PRELOAD=libjemalloc.so.2 \
    MALLOC_CONF=background_thread:true,dirty_decay_ms:5000,muzzy_decay_ms:5000
USER your_spotify
VOLUME /data/imports
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=6s --start-period=60s --start-interval=2s \
    CMD ["/app/your_spotify", "healthcheck"]
CMD ["/app/your_spotify"]
