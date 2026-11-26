use std::error::Error;
use std::fmt;
use std::io;
use std::net::SocketAddr;

/// Everything that can stop a service before or while it serves.
#[derive(Debug)]
pub enum StartupError {
    /// `BIND_ADDR` is set but is not a valid `ip:port`. The value is never kept.
    InvalidBindAddress,
    Logging(Box<dyn Error + Send + Sync>),
    Runtime(io::Error),
    Bind {
        addr: SocketAddr,
        source: io::Error,
    },
    Serve(io::Error),
    /// A service could not prepare itself (database, keys, configuration) before serving.
    Start(String),
}

impl fmt::Display for StartupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBindAddress => f.write_str("BIND_ADDR is not a valid ip:port address"),
            Self::Logging(source) => write!(f, "cannot initialise logging: {source}"),
            Self::Runtime(source) => write!(f, "cannot start the async runtime: {source}"),
            Self::Bind { addr, source } => write!(f, "cannot bind {addr}: {source}"),
            Self::Serve(source) => write!(f, "server stopped with an error: {source}"),
            Self::Start(message) => write!(f, "cannot start: {message}"),
        }
    }
}

impl Error for StartupError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidBindAddress | Self::Start(_) => None,
            Self::Logging(source) => Some(source.as_ref()),
            Self::Runtime(source) | Self::Serve(source) | Self::Bind { source, .. } => Some(source),
        }
    }
}
