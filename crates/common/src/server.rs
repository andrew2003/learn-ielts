use std::process::ExitCode;

use axum::Router;
use tokio::net::TcpListener;

use crate::config::resolve_bind_address;
use crate::error::StartupError;
use crate::logging;

const BIND_ADDR_VAR: &str = "BIND_ADDR";

/// Initialises logging, binds the address and serves `router` until the process is stopped.
pub fn run(service: &'static str, default_port: u16, router: Router) -> ExitCode {
    if let Err(error) = logging::init() {
        eprintln!("{service}: {error}");
        return ExitCode::FAILURE;
    }
    match serve(service, default_port, router) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log_failure(service, &error);
            ExitCode::FAILURE
        }
    }
}

fn log_failure(service: &'static str, error: &StartupError) {
    match error {
        StartupError::Bind { addr, source } => {
            tracing::error!(service, addr = %addr, error = %source, "cannot bind address");
        }
        other => tracing::error!(service, error = %other, "service stopped"),
    }
}

fn serve(service: &'static str, default_port: u16, router: Router) -> Result<(), StartupError> {
    let raw = std::env::var_os(BIND_ADDR_VAR);
    let addr = resolve_bind_address(raw.as_deref(), default_port)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(StartupError::Runtime)?;
    runtime.block_on(async {
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|source| StartupError::Bind { addr, source })?;
        let bound = listener
            .local_addr()
            .map_err(|source| StartupError::Bind { addr, source })?;
        tracing::info!(service, addr = %bound, "listening");
        axum::serve(listener, router)
            .await
            .map_err(StartupError::Serve)
    })
}
