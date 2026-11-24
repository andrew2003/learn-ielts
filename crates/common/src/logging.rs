use tracing::Level;

use crate::error::StartupError;

/// JSON lines on stdout, level INFO, event fields at the top level, UTC timestamps.
pub fn init() -> Result<(), StartupError> {
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_max_level(Level::INFO)
        .with_writer(std::io::stdout)
        .try_init()
        .map_err(StartupError::Logging)
}
