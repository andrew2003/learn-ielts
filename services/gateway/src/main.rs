use std::net::SocketAddr;
use std::process::ExitCode;

use axum::Router;
use common::error::StartupError;
use gateway::{Config, DEFAULT_PORT, Deps, SERVICE, build_app};

fn main() -> ExitCode {
    common::server::run_with(SERVICE, DEFAULT_PORT, start)
}

async fn start(bound: SocketAddr) -> Result<Router, StartupError> {
    let config = Config::from_lookup(bound, |name| std::env::var(name).ok())
        .map_err(|error| StartupError::Start(error.to_string()))?;
    Ok(build_app(config, Deps::system()).await.into_router())
}
