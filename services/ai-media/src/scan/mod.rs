//! Looking for viruses in a file before anything opens it. The name of what was found is never
//! kept: not in a code, an output, an event or a log.

use futures_util::future::BoxFuture;
use serde::Serialize;

use crate::domain::codes::JobError;

pub mod builtin;
pub mod clamd;

pub use builtin::BuiltinScanner;
pub use clamd::ClamdScanner;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanState {
    Clean,
    Infected,
    /// No engine could say.
    Unscanned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    Clamd,
    Builtin,
}

impl ScanState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Infected => "infected",
            Self::Unscanned => "unscanned",
        }
    }
}

impl Engine {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Clamd => "clamd",
            Self::Builtin => "builtin",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanVerdict {
    pub state: ScanState,
    pub engine: Engine,
}

pub trait Scanner: Send + Sync {
    /// An engine that cannot answer is an error (`SANDBOX_UNAVAILABLE`), never "clean".
    fn scan<'a>(&'a self, bytes: &'a [u8]) -> BoxFuture<'a, Result<ScanVerdict, JobError>>;
}
