//! A sandbox that runs a closure instead of a container, for tests of the code around it.

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::future::BoxFuture;

use super::{FileSandbox, SandboxError, SandboxJob, SandboxOutput, WorkDir};

/// What the closure sees: where the inputs are and where the output goes.
pub struct FakeCall {
    pub command: Vec<String>,
    pub input_dir: PathBuf,
    pub out_dir: PathBuf,
}

/// What the closure returns: an exit code and standard output, or an error.
pub type FakeResult = Result<(i32, String), SandboxError>;

type Behaviour = dyn Fn(FakeCall) -> BoxFuture<'static, FakeResult> + Send + Sync;

pub struct FakeSandbox {
    behaviour: Arc<Behaviour>,
}

impl FakeSandbox {
    pub fn new<F>(behaviour: F) -> Self
    where
        F: Fn(FakeCall) -> BoxFuture<'static, FakeResult> + Send + Sync + 'static,
    {
        Self {
            behaviour: Arc::new(behaviour),
        }
    }
}

impl FileSandbox for FakeSandbox {
    fn run(&self, job: SandboxJob) -> BoxFuture<'_, Result<SandboxOutput, SandboxError>> {
        Box::pin(async move {
            let root = std::env::temp_dir().join(format!("lis-fake-{}", uuid::Uuid::now_v7()));
            let work = WorkDir::new(root);
            let input_dir = work.input_dir();
            let out_dir = work.out_dir();
            std::fs::create_dir_all(&input_dir).map_err(|_| SandboxError::Internal)?;
            std::fs::create_dir_all(&out_dir).map_err(|_| SandboxError::Internal)?;
            for file in &job.inputs {
                std::fs::write(input_dir.join(&file.name), &file.bytes)
                    .map_err(|_| SandboxError::Internal)?;
            }
            let (exit_code, stdout) = (self.behaviour)(FakeCall {
                command: job.command.clone(),
                input_dir,
                out_dir,
            })
            .await?;
            Ok(SandboxOutput {
                exit_code,
                stdout,
                work,
            })
        })
    }
}
