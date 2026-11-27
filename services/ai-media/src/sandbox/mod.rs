//! Running a program on a file from a stranger, apart from everything else. A sandbox has no
//! network, a read-only root, hard limits on time, memory, processes and output, and is gone
//! when the call ends, on every path. [`FileSandbox`] is the one place that knows how; today the
//! only real implementation starts a Docker container.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;

use crate::domain::codes::{JobCode, JobError};

pub mod docker;
pub mod fake;

/// What a running sandbox asks of the job that started it, and tells it.
pub trait Monitor: Send + Sync {
    /// `true` once the job was cancelled or lost its lease: the sandbox is killed.
    fn cancelled(&self) -> BoxFuture<'_, bool>;
    /// Progress of the program inside, 0 to 100, as it writes it to `/out/progress`.
    fn progress(&self, percent: u8) -> BoxFuture<'_, ()>;
}

/// A monitor that never cancels and ignores progress.
pub struct NoMonitor;

impl Monitor for NoMonitor {
    fn cancelled(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }

    fn progress(&self, _percent: u8) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SandboxLimits {
    pub memory_mb: u64,
    pub cpus: f64,
    pub pids: u64,
    /// The program is killed when `/out` holds more than this.
    pub max_output_bytes: u64,
    /// The largest single file the program may write (`ulimit -f`).
    pub max_file_bytes: u64,
    pub deadline: Duration,
}

/// A file put at `/in/<name>` before the program starts (mode 0400).
pub struct InputFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

pub struct SandboxJob {
    /// Part of the name of the container: the job and the attempt.
    pub label: String,
    pub command: Vec<String>,
    pub inputs: Vec<InputFile>,
    pub limits: SandboxLimits,
    pub monitor: Arc<dyn Monitor>,
}

/// A temporary folder with `in` and `out`; it deletes itself when dropped.
pub struct WorkDir {
    root: PathBuf,
}

impl WorkDir {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn input_dir(&self) -> PathBuf {
        self.root.join("in")
    }

    pub fn out_dir(&self) -> PathBuf {
        self.root.join("out")
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A program that ran to its end (any exit code). `out` holds what it wrote; it is deleted when
/// this value is dropped.
pub struct SandboxOutput {
    pub exit_code: i32,
    /// Standard output, cut at 64 KiB. Standard error is never kept: it may quote the file.
    pub stdout: String,
    pub work: WorkDir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SandboxError {
    #[error("the program ran past its deadline")]
    Timeout,
    #[error("the program wrote more than the output limit")]
    OutputTooLarge,
    #[error("the program ran out of memory")]
    OutOfMemory,
    #[error("the job was cancelled")]
    Cancelled,
    #[error("the sandbox cannot be started")]
    Unavailable,
    #[error("the sandbox failed")]
    Internal,
}

impl SandboxError {
    /// The code a job fails with.
    pub fn job_error(self) -> JobError {
        match self {
            Self::Timeout => JobError::retryable(JobCode::FileTimeout),
            Self::OutputTooLarge | Self::OutOfMemory => JobError::permanent(JobCode::InputTooLarge),
            Self::Cancelled => JobError::permanent(JobCode::Cancelled),
            Self::Unavailable => JobError::retryable(JobCode::SandboxUnavailable),
            Self::Internal => JobError::retryable(JobCode::Internal),
        }
    }
}

pub trait FileSandbox: Send + Sync {
    fn run(&self, job: SandboxJob) -> BoxFuture<'_, Result<SandboxOutput, SandboxError>>;
}
