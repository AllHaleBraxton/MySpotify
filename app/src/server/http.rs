//! Puts all routes together, with what applies to every request: security
//! headers, compression, metrics and the access log.

use axum::{
    Router,
    extract::{MatchedPath, Request, State},
    http::{HeaderName, HeaderValue, Method, header},
    middleware::{Next, from_fn, from_fn_with_state},
    response::Response,
};
use leptos::{
    config::LeptosOptions,
    context::{provide_context, use_context},
    nonce::use_nonce,
    prelude::IntoView,
};
use leptos_axum::{
    LeptosRoutes, ResponseOptions, file_and_error_handler_with_context,
    generate_route_list_with_exclusions, render_app_to_stream_with_context,
};
use tower_http::{
    compression::CompressionLayer,
    cors::{AllowHeaders, AllowOrigin, CorsLayer},
    services::ServeDir,
    trace::{DefaultOnFailure, DefaultOnResponse, TraceLayer},
};
use tracing::Level;

use super::{
    config::AllowedOrigins,
    metrics::measure,
    negotiation::{self, SHARED_ROUTES},
    routes, snapshot,
    state::AppState,
};
use crate::app::{App, shell};

/// For everything but pages: nothing may be loaded or framed.
const API_CSP: &str = "default-src 'none'; object-src 'none'; frame-ancestors 'none'";

pub fn router(state: AppState) -> Router {
    let shared = SHARED_ROUTES.map(str::to_owned).to_vec();
    let pages = generate_route_list_with_exclusions(App, Some(shared));
    let context = {
        let state = state.clone();
        move || provide_context(state.clone())
    };
    let shell = |options: LeptosOptions| {
        set_page_policy(&options);
        shell(options)
    };

    let page = {
        let options = state.leptos.clone();
        move || shell(options.clone())
    };
    // Outside of the CORS rules, which are only for the API.
    let rest = routes::rest::router()
        .layer(cors(&state.config.cors))
        .layer(from_fn_with_state(
            (state.clone(), context.clone(), page.clone()),
            page_or_json,
        ));
    let pages = Router::new()
        .leptos_routes_with_context(&state, pages, context.clone(), page)
        .fallback(file_and_error_handler_with_context::<AppState, _>(
            context, shell,
        ))
        .layer(from_fn_with_state(state.clone(), snapshot::provide));

    // Unlike the fallback, this answers "not modified" to browsers that ask.
    let code = ServeDir::new(format!("{}/pkg", state.leptos.site_root));

    Router::new()
        .merge(rest)
        .nest_service("/pkg", code)
        .merge(routes::oauth::router())
        .merge(routes::import::router())
        .merge(routes::metrics::router())
        .merge(pages)
        .layer(CompressionLayer::new())
        .layer(from_fn(security_headers))
        .layer(from_fn_with_state(state.clone(), measure))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(access_log_span)
                .on_response(DefaultOnResponse::new().level(Level::INFO))
                .on_failure(DefaultOnFailure::new().level(Level::ERROR)),
        )
        // Asked every few seconds, so it stays out of the access log.
        .merge(routes::health::router())
        .with_state(state)
}

/// Draws the page if a browser opens an address that is also part of the API.
async fn page_or_json<C, P, V>(
    State((state, context, page)): State<(AppState, C, P)>,
    mut request: Request,
    next: Next,
) -> Response
where
    C: Fn() + Clone + Send + Sync + 'static,
    P: Fn() -> V + Clone + Send + Sync + 'static,
    V: IntoView + 'static,
{
    if !negotiation::is_shared(&request) {
        return next.run(request).await;
    }
    let mut response = if !negotiation::wants_page(&request) {
        next.run(request).await
    } else if let Err(error) = snapshot::attach(&state, &mut request).await {
        error
    } else {
        render_app_to_stream_with_context(context, page)(request).await
    };
    negotiation::mark(&mut response);
    response
}

/// Without the query, because it can hold a login code or a public token.
fn access_log_span(request: &Request) -> tracing::Span {
    let path = request.uri().path();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or(path, MatchedPath::as_str);
    tracing::info_span!("request", method = %request.method(), path, route)
}

/// Runs once per page, while its first bytes are being prepared. The scripts
/// that start the app carry the nonce, and no other inline script runs.
fn set_page_policy(options: &LeptosOptions) {
    let (Some(response), Some(state), Some(nonce)) = (
        use_context::<ResponseOptions>(),
        use_context::<AppState>(),
        use_nonce(),
    ) else {
        // The strict policy stays, so the page shows without scripts.
        tracing::error!("a page was rendered outside of a request");
        return;
    };
    let policy = page_policy(
        &nonce,
        &state.config.frame_ancestors,
        reload_source(options),
    );
    match HeaderValue::from_str(&policy) {
        Ok(policy) => response.insert_header(header::CONTENT_SECURITY_POLICY, policy),
        Err(error) => tracing::error!(%error, "invalid content security policy"),
    }
}

/// `unsafe-inline` for styles is the original's rule: components position
/// things with `style` attributes, which cannot carry a nonce.
fn page_policy(nonce: &str, frame_ancestors: &str, reload: Option<String>) -> String {
    let reload = reload
        .map(|source| format!(" {source}"))
        .unwrap_or_default();
    format!(
        "default-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; \
         script-src 'self' 'nonce-{nonce}' 'wasm-unsafe-eval'; \
         style-src 'self' 'unsafe-inline'; \
         img-src 'self' https://*.spotifycdn.com https://*.scdn.co; \
         connect-src 'self'{reload}; frame-ancestors {frame_ancestors}"
    )
}

/// `cargo leptos watch` tells open pages to reload over a web socket.
fn reload_source(options: &LeptosOptions) -> Option<String> {
    let port = options.reload_external_port.unwrap_or(options.reload_port);
    std::env::var_os("LEPTOS_WATCH").map(|_| format!("ws://*:{port}"))
}

async fn security_headers(request: Request, next: Next) -> Response {
    let is_code = request.uri().path().starts_with("/pkg/");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let is_page = headers
        .get(header::CONTENT_TYPE)
        .is_some_and(|value| value.as_bytes().starts_with(b"text/html"));
    if is_page {
        // Proxies such as Cloudflare rewrite scripts in pages, and the policy
        // then blocks them. "no-transform" forbids that.
        let value = HeaderValue::from_static("private, no-cache, no-transform");
        headers.insert(header::CACHE_CONTROL, value);
    } else if is_code {
        // The names stay the same in each version, and files of two versions
        // do not work together.
        let value = HeaderValue::from_static("no-cache");
        headers.insert(header::CACHE_CONTROL, value);
    }
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(API_CSP));
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // Addresses of shared pages contain a public token.
        (header::REFERRER_POLICY, "same-origin"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

/// Lets pages on other sites read the REST routes. Server functions are not
/// included: only this app calls them.
fn cors(allowed: &AllowedOrigins) -> CorsLayer {
    let origins = match allowed {
        AllowedOrigins::All => AllowOrigin::mirror_request(),
        AllowedOrigins::Only(origins) => AllowOrigin::list(origins.clone()),
    };
    CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::PUT, Method::POST, Method::DELETE])
        .allow_headers(AllowHeaders::mirror_request())
        .allow_credentials(true)
        .vary([
            header::ORIGIN,
            HeaderName::from_static("access-control-request-headers"),
        ])
}
