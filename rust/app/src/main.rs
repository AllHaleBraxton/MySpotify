// The types of nested views are deeper than the default of 128 allows.
#![recursion_limit = "256"]
use std::{io::IsTerminal, net::SocketAddr, process::ExitCode, time::Duration};

use app::server::{
    config::{Config, ConfigError},
    db, http,
    jobs::startup,
    spotify::Addresses,
    state::AppState,
};
use leptos::config::{LeptosOptions, get_configuration};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    let result = match std::env::args().nth(1).as_deref() {
        None => run()
            .await
            .map_err(|error| format!("Your Spotify cannot run: {error}")),
        Some("healthcheck") => check_health().await.map_err(|error| error.to_string()),
        Some(_) => Err("the only command is `healthcheck`".to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(config.log_filter()))
        // No color codes in the logs of a container
        .with_ansi(std::io::stdout().is_terminal())
        .init();

    let options = leptos_options(config.port)?;
    let address = options.site_addr;

    let pool = db::connect(config.database_url.expose())
        .await
        .map_err(|error| format!("cannot use PostgreSQL at DATABASE_URL: {error}"))?;
    if !db::users::timezone_exists(&pool, &config.timezone).await? {
        return Err(ConfigError::Invalid {
            name: "TIMEZONE",
            expected: "a name such as Europe/Paris",
        }
        .into());
    }
    let state = AppState::new(config, options, pool, Addresses::default()).await?;
    startup::prepare(&state).await?;

    let listener = TcpListener::bind(address).await?;
    startup::spawn_background_work(&state);
    tracing::info!("listening on http://{address}");
    axum::serve(listener, http::router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

fn leptos_options(port: Option<u16>) -> Result<LeptosOptions, Box<dyn std::error::Error>> {
    let mut options = get_configuration(None)?.leptos_options;
    if let Some(port) = port {
        options.site_addr.set_port(port);
    }
    Ok(options)
}

/// Asks the app that already runs on this machine. The Docker image has no other
/// program that could.
async fn check_health() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT")
        .ok()
        .and_then(|port| port.parse().ok());
    let port = leptos_options(port)?.site_addr.port();
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .no_proxy()
        .build()?
        .get(format!("http://{address}/health"))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

/// Ctrl+C, or SIGTERM as sent by `docker stop`.
async fn shutdown_signal() {
    let interrupt = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "cannot listen for Ctrl+C");
            // Keep serving instead of shutting down at once.
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
}
