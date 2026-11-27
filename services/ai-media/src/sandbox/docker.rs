//! The sandbox as one Docker container per job, driven by the Docker command line.
//!
//! The container has no network, a read-only root, no capabilities, the host user, and limits on
//! memory, processes, files and time. `/in` is read-only and `/out` is the only place to write
//! (besides a small `/tmp` that cannot run programs). There is no `--rm`: the runner reads the
//! exit code and the out-of-memory flag first, then removes the container itself, on every path.
//!
//! Whoever can start containers owns the machine, so the service must run as a normal user in
//! the `docker` group on an account that holds nothing else secret. Rootless Docker or gVisor
//! would only change this file.

use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::Semaphore;
use tokio::time::Instant;
use uuid::Uuid;

use super::{
    FileSandbox, InputFile, Monitor, SandboxError, SandboxJob, SandboxLimits, SandboxOutput,
    WorkDir,
};

pub const LABEL: &str = "learn-ielts.sandbox=1";
const TICK: Duration = Duration::from_millis(500);
const DOCKER_CALL: Duration = Duration::from_secs(60);
const STDOUT_LIMIT: u64 = 64 * 1024;
const MAX_OUTPUT_FILES: usize = 100_000;
const KILLED_EXIT_CODE: i32 = 137;

#[derive(Debug, Clone)]
pub struct DockerSettings {
    /// The Docker command line program.
    pub docker: String,
    pub image: String,
    /// Where job folders are made.
    pub tmp_base: PathBuf,
    /// Containers that may run at once.
    pub parallel: usize,
}

pub struct DockerSandbox {
    settings: DockerSettings,
    permits: Arc<Semaphore>,
}

/// Removes the container when the future that owns it is dropped before the clean removal.
struct ContainerGuard {
    docker: String,
    name: String,
    armed: bool,
}

impl Drop for ContainerGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::process::Command::new(&self.docker)
                .args(["rm", "-f", &self.name])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

fn clean_label(label: &str) -> String {
    let cleaned: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(60)
        .collect();
    if cleaned.is_empty() {
        "job".to_owned()
    } else {
        cleaned
    }
}

/// `lis-<job>-<attempt>-<random>`.
fn unique_name(label: &str) -> String {
    let random = Uuid::now_v7().simple().to_string();
    format!("lis-{}-{}", clean_label(label), &random[24..])
}

fn make_dir(path: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new().mode(0o700).create(path)
}

fn prepare(root: &Path, inputs: &[InputFile]) -> std::io::Result<(u32, u32)> {
    make_dir(root)?;
    make_dir(&root.join("in"))?;
    make_dir(&root.join("out"))?;
    for file in inputs {
        let mut handle = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o400)
            .open(root.join("in").join(&file.name))?;
        std::io::Write::write_all(&mut handle, &file.bytes)?;
    }
    let meta = std::fs::metadata(root)?;
    Ok((meta.uid(), meta.gid()))
}

/// Size of everything under `path`; `None` when there are too many files to count.
fn tree_size(path: &Path) -> Option<u64> {
    let mut total = 0u64;
    let mut files = 0usize;
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.path().symlink_metadata() else {
                continue;
            };
            files += 1;
            if files > MAX_OUTPUT_FILES {
                return None;
            }
            if meta.is_dir() {
                pending.push(entry.path());
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    Some(total)
}

fn read_progress(out_dir: &Path) -> Option<u8> {
    let text = std::fs::read_to_string(out_dir.join("progress")).ok()?;
    text.trim().parse::<u8>().ok().filter(|p| *p <= 100)
}

impl DockerSandbox {
    pub fn new(settings: DockerSettings) -> Self {
        let parallel = settings.parallel.max(1);
        Self {
            settings,
            permits: Arc::new(Semaphore::new(parallel)),
        }
    }

    /// The arguments of `docker create`, all the flags of the sandbox.
    pub fn create_args(
        &self,
        name: &str,
        work: &Path,
        limits: &SandboxLimits,
        user: (u32, u32),
        command: &[String],
    ) -> Vec<String> {
        let memory = format!("{}m", limits.memory_mb);
        let mut args: Vec<String> = [
            "create",
            "--name",
            name,
            "--label",
            LABEL,
            "--network",
            "none",
            "--read-only",
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "--user",
            &format!("{}:{}", user.0, user.1),
            "--memory",
            &memory,
            "--memory-swap",
            &memory,
            "--cpus",
            &format!("{}", limits.cpus),
            "--pids-limit",
            &limits.pids.to_string(),
            "--ulimit",
            &format!("fsize={0}:{0}", limits.max_file_bytes),
            "--ulimit",
            "nofile=256:256",
            "--tmpfs",
            "/tmp:rw,noexec,nosuid,size=256m",
            "--init",
            "--log-driver",
            "json-file",
            "--log-opt",
            "max-size=256k",
            "--log-opt",
            "max-file=1",
            "--workdir",
            "/tmp",
            "-e",
            "HOME=/tmp",
            "-e",
            "LANG=C.UTF-8",
            "-e",
            "PYTHONDONTWRITEBYTECODE=1",
            "-v",
            &format!("{}:/in:ro", work.join("in").display()),
            "-v",
            &format!("{}:/out:rw", work.join("out").display()),
            &self.settings.image,
        ]
        .iter()
        .map(|part| (*part).to_owned())
        .collect();
        args.extend(command.iter().cloned());
        args
    }

    /// One Docker call. A program that cannot start, or a call that hangs, is `Unavailable`.
    async fn call(&self, args: &[String]) -> Result<(i32, Vec<u8>), SandboxError> {
        let work = Command::new(&self.settings.docker)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output();
        match tokio::time::timeout(DOCKER_CALL, work).await {
            Ok(Ok(out)) => Ok((out.status.code().unwrap_or(-1), out.stdout)),
            Ok(Err(_)) | Err(_) => Err(SandboxError::Unavailable),
        }
    }

    async fn force_remove(&self, name: &str) {
        let args = ["rm".to_owned(), "-f".to_owned(), name.to_owned()];
        let _ = self.call(&args).await;
    }

    /// Waits for the container to end by itself, or stops it: deadline, too much output, cancel.
    async fn supervise(
        &self,
        name: &str,
        out_dir: &Path,
        limits: &SandboxLimits,
        monitor: &dyn Monitor,
    ) -> Result<(), SandboxError> {
        let mut waiter = Command::new(&self.settings.docker)
            .args(["wait", name])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| SandboxError::Unavailable)?;
        let started = Instant::now();
        let mut ticker = tokio::time::interval(TICK);
        let mut ticks = 0u64;
        let mut last_progress: Option<u8> = None;
        loop {
            tokio::select! {
                _ = waiter.wait() => return Ok(()),
                _ = ticker.tick() => {}
            }
            ticks += 1;
            if started.elapsed() >= limits.deadline {
                return Err(SandboxError::Timeout);
            }
            let dir = out_dir.to_path_buf();
            let size = tokio::task::spawn_blocking(move || tree_size(&dir))
                .await
                .map_err(|_| SandboxError::Internal)?;
            if size.is_none_or(|size| size > limits.max_output_bytes) {
                return Err(SandboxError::OutputTooLarge);
            }
            if let Some(percent) = read_progress(out_dir)
                && last_progress != Some(percent)
            {
                last_progress = Some(percent);
                monitor.progress(percent).await;
            }
            if ticks.is_multiple_of(2) && monitor.cancelled().await {
                return Err(SandboxError::Cancelled);
            }
        }
    }

    async fn stdout_of(&self, name: &str) -> String {
        let spawned = Command::new(&self.settings.docker)
            .args(["logs", name])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn();
        let Ok(mut child) = spawned else {
            return String::new();
        };
        let mut bytes = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            let _ = tokio::time::timeout(
                DOCKER_CALL,
                stdout.take(STDOUT_LIMIT).read_to_end(&mut bytes),
            )
            .await;
        }
        let _ = child.kill().await;
        String::from_utf8_lossy(&bytes).into_owned()
    }

    async fn run_job(&self, job: SandboxJob) -> Result<SandboxOutput, SandboxError> {
        let _permit = self
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| SandboxError::Internal)?;
        let SandboxJob {
            label,
            command,
            inputs,
            limits,
            monitor,
        } = job;
        let name = unique_name(&label);
        let work = WorkDir::new(self.settings.tmp_base.join(&name));
        let root = work.root().to_path_buf();
        let user = tokio::task::spawn_blocking(move || prepare(&root, &inputs))
            .await
            .map_err(|_| SandboxError::Internal)?
            .map_err(|_| SandboxError::Internal)?;
        let args = self.create_args(&name, work.root(), &limits, user, &command);
        let (code, _) = self.call(&args).await?;
        if code != 0 {
            return Err(SandboxError::Unavailable);
        }
        let mut guard = ContainerGuard {
            docker: self.settings.docker.clone(),
            name: name.clone(),
            armed: true,
        };
        let (code, _) = self.call(&["start".to_owned(), name.clone()]).await?;
        if code != 0 {
            return Err(SandboxError::Unavailable);
        }
        let result = self
            .supervise(&name, &work.out_dir(), &limits, monitor.as_ref())
            .await;
        let finished = match result {
            Ok(()) => self.finished(&name, &work, &limits).await,
            Err(error) => Err(error),
        };
        let stdout = if finished.is_ok() {
            self.stdout_of(&name).await
        } else {
            String::new()
        };
        self.force_remove(&name).await;
        guard.armed = false;
        let exit_code = finished?;
        Ok(SandboxOutput {
            exit_code,
            stdout,
            work,
        })
    }

    /// The exit code of a container that stopped by itself, or why it stopped badly.
    async fn finished(
        &self,
        name: &str,
        work: &WorkDir,
        limits: &SandboxLimits,
    ) -> Result<i32, SandboxError> {
        let args = [
            "inspect".to_owned(),
            "-f".to_owned(),
            "{{.State.OOMKilled}} {{.State.ExitCode}}".to_owned(),
            name.to_owned(),
        ];
        let (code, stdout) = self.call(&args).await?;
        if code != 0 {
            return Err(SandboxError::Internal);
        }
        let text = String::from_utf8_lossy(&stdout).into_owned();
        let mut parts = text.split_whitespace();
        let oom = parts.next() == Some("true");
        let exit_code: i32 = parts
            .next()
            .and_then(|part| part.parse().ok())
            .ok_or(SandboxError::Internal)?;
        let dir = work.out_dir();
        let size = tokio::task::spawn_blocking(move || tree_size(&dir))
            .await
            .map_err(|_| SandboxError::Internal)?;
        if size.is_none_or(|size| size > limits.max_output_bytes) {
            return Err(SandboxError::OutputTooLarge);
        }
        if oom || exit_code == KILLED_EXIT_CODE {
            return Err(SandboxError::OutOfMemory);
        }
        Ok(exit_code)
    }

    /// Removes containers with the sandbox label that were made more than `older_than` ago (a
    /// crash may have left them). A younger one may belong to another running copy of the
    /// service. Returns how many were removed; a Docker that does not answer removes none.
    pub async fn reap_leftovers(&self, older_than: Duration) -> usize {
        let args = [
            "ps".to_owned(),
            "-aq".to_owned(),
            "--no-trunc".to_owned(),
            "--filter".to_owned(),
            format!("label={LABEL}"),
        ];
        let Ok((0, listed)) = self.call(&args).await else {
            return 0;
        };
        let ids: Vec<String> = String::from_utf8_lossy(&listed)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let mut removed = 0;
        for id in ids {
            let args = [
                "inspect".to_owned(),
                "-f".to_owned(),
                "{{.Created}}".to_owned(),
                id.clone(),
            ];
            let Ok((0, created)) = self.call(&args).await else {
                continue;
            };
            let created = String::from_utf8_lossy(&created);
            let old_enough = OffsetDateTime::parse(created.trim(), &Rfc3339)
                .ok()
                .is_some_and(|at| {
                    OffsetDateTime::now_utc() - at
                        >= time::Duration::try_from(older_than).unwrap_or(time::Duration::MAX)
                });
            if old_enough {
                self.force_remove(&id).await;
                removed += 1;
            }
        }
        removed
    }
}

impl FileSandbox for DockerSandbox {
    fn run(&self, job: SandboxJob) -> BoxFuture<'_, Result<SandboxOutput, SandboxError>> {
        Box::pin(self.run_job(job))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::NoMonitor;

    fn limits() -> SandboxLimits {
        SandboxLimits {
            memory_mb: 512,
            cpus: 2.0,
            pids: 64,
            max_output_bytes: 1 << 20,
            max_file_bytes: 1 << 20,
            deadline: Duration::from_secs(10),
        }
    }

    fn sandbox() -> DockerSandbox {
        DockerSandbox::new(DockerSettings {
            docker: "docker".to_owned(),
            image: "learn-ielts/file-sandbox:1".to_owned(),
            tmp_base: PathBuf::from("/tmp"),
            parallel: 1,
        })
    }

    #[test]
    fn f01_r29_every_flag_of_the_sandbox_is_there() {
        let args = sandbox().create_args(
            "lis-x",
            Path::new("/tmp/lis-x"),
            &limits(),
            (1000, 1001),
            &["true".to_owned()],
        );
        let line = args.join(" ");
        for flag in [
            "--network none",
            "--read-only",
            "--cap-drop ALL",
            "--security-opt no-new-privileges",
            "--user 1000:1001",
            "--memory 512m",
            "--memory-swap 512m",
            "--cpus 2",
            "--pids-limit 64",
            "--ulimit fsize=1048576:1048576",
            "--ulimit nofile=256:256",
            "--tmpfs /tmp:rw,noexec,nosuid,size=256m",
            "--init",
            "--label learn-ielts.sandbox=1",
            "-v /tmp/lis-x/in:/in:ro",
            "-v /tmp/lis-x/out:/out:rw",
            "-e HOME=/tmp",
            "-e LANG=C.UTF-8",
            "-e PYTHONDONTWRITEBYTECODE=1",
        ] {
            assert!(line.contains(flag), "{flag} missing in {line}");
        }
        assert!(!line.contains("--rm"));
        assert!(!line.contains("docker.sock"));
        assert!(line.ends_with("learn-ielts/file-sandbox:1 true"));
    }

    #[test]
    fn container_names_are_unique_and_safe() {
        let a = unique_name("018f.job_ID/1");
        let b = unique_name("018f.job_ID/1");
        assert_ne!(a, b);
        assert!(a.starts_with("lis-018f-job-id-1-"));
        assert!(
            a.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        );
    }

    #[tokio::test]
    async fn a_missing_docker_is_unavailable_and_leaves_nothing() {
        let base = std::env::temp_dir().join(format!("lis-unit-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&base).unwrap_or_default();
        let sandbox = DockerSandbox::new(DockerSettings {
            docker: "/nonexistent/docker".to_owned(),
            image: "x".to_owned(),
            tmp_base: base.clone(),
            parallel: 1,
        });
        let result = sandbox
            .run(SandboxJob {
                label: "unit".to_owned(),
                command: vec!["true".to_owned()],
                inputs: vec![],
                limits: limits(),
                monitor: Arc::new(NoMonitor),
            })
            .await;
        assert_eq!(result.err(), Some(SandboxError::Unavailable));
        let left = std::fs::read_dir(&base).map(Iterator::count).unwrap_or(0);
        assert_eq!(left, 0);
        let _ = std::fs::remove_dir_all(&base);
    }
}
