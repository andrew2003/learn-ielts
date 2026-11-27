#![cfg(test)]
// Needs Docker. Run with: flock /tmp/learn-ielts-docker-tests.lock cargo test -p ai-media --test t1_32_sandbox

mod support;

use std::net::TcpListener;
use std::os::unix::fs::MetadataExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use ai_media::domain::codes::JobCode;
use ai_media::sandbox::{
    FileSandbox, InputFile, Monitor, NoMonitor, SandboxError, SandboxJob, SandboxLimits,
};
use futures_util::future::BoxFuture;
use support::files::{containers_of, docker_sandbox, folders_of};
use uuid::Uuid;

fn limits(deadline_secs: u64) -> SandboxLimits {
    SandboxLimits {
        memory_mb: 256,
        cpus: 1.0,
        pids: 64,
        max_output_bytes: 64 * 1024 * 1024,
        max_file_bytes: 64 * 1024 * 1024,
        deadline: Duration::from_secs(deadline_secs),
    }
}

fn job_with(
    label: &str,
    command: &[&str],
    limits: SandboxLimits,
    monitor: Arc<dyn Monitor>,
) -> SandboxJob {
    SandboxJob {
        label: label.to_owned(),
        command: command.iter().map(|part| (*part).to_owned()).collect(),
        inputs: vec![InputFile {
            name: "source.txt".to_owned(),
            bytes: b"hello".to_vec(),
        }],
        limits,
        monitor,
    }
}

fn job(label: &str, command: &[&str], limits: SandboxLimits) -> SandboxJob {
    job_with(label, command, limits, Arc::new(NoMonitor))
}

fn label() -> String {
    Uuid::now_v7().to_string()
}

fn process_count() -> usize {
    std::fs::read_dir("/proc")
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .chars()
                        .all(|c| c.is_ascii_digit())
                })
                .count()
        })
        .unwrap_or(0)
}

/// An address of this machine that is not loopback: where a container could reach the listener.
fn host_address() -> String {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    socket.connect("192.0.2.1:9").unwrap();
    socket.local_addr().unwrap().ip().to_string()
}

#[tokio::test]
async fn the_program_runs_reads_its_input_and_writes_its_output() {
    let sandbox = docker_sandbox();
    let finished = sandbox
        .run(job(
            &label(),
            &["sh", "-c", "cat /in/source.txt > /out/copy; echo done"],
            limits(30),
        ))
        .await
        .unwrap();
    assert_eq!(finished.exit_code, 0);
    assert_eq!(finished.stdout.trim(), "done");
    assert_eq!(
        std::fs::read(finished.work.out_dir().join("copy")).unwrap(),
        b"hello"
    );
    let root = finished.work.root().to_path_buf();
    drop(finished);
    assert!(!root.exists());
}

#[tokio::test]
async fn a_program_that_fails_returns_its_exit_code() {
    let sandbox = docker_sandbox();
    let finished = sandbox
        .run(job(&label(), &["sh", "-c", "exit 10"], limits(30)))
        .await
        .unwrap();
    assert_eq!(finished.exit_code, 10);
}

#[tokio::test]
async fn f01_r29_sandbox_has_no_network() {
    let sandbox = docker_sandbox();
    let listener = TcpListener::bind("0.0.0.0:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let host = host_address();
    let script = format!(
        "import socket,sys\n\
         try:\n    socket.create_connection(('{host}', {port}), timeout=3); sys.exit(1)\nexcept OSError:\n    pass\n\
         try:\n    socket.create_connection(('172.17.0.1', {port}), timeout=3); sys.exit(2)\nexcept OSError:\n    pass\n\
         try:\n    socket.gethostbyname('example.com'); sys.exit(3)\nexcept OSError:\n    pass\n\
         sys.exit(7)\n"
    );
    let finished = sandbox
        .run(job(&label(), &["python3", "-c", &script], limits(60)))
        .await
        .unwrap();
    assert_eq!(finished.exit_code, 7, "the container reached the network");
    assert!(
        listener.accept().is_err(),
        "the listener saw a connection from the container"
    );
}

#[tokio::test]
async fn f01_r29_endless_command_is_stopped_at_the_deadline() {
    let sandbox = docker_sandbox();
    let id = Uuid::now_v7();
    let started = Instant::now();
    let result = sandbox
        .run(job(
            &id.to_string(),
            &["sh", "-c", "while :; do :; done"],
            limits(3),
        ))
        .await;
    assert_eq!(result.err(), Some(SandboxError::Timeout));
    assert!(
        started.elapsed() < Duration::from_secs(3 + 5),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(containers_of(id), 0);
    assert_eq!(folders_of(&id.to_string()), 0);
    assert_eq!(SandboxError::Timeout.job_error().code, JobCode::FileTimeout);
    assert!(SandboxError::Timeout.job_error().retryable);
}

#[tokio::test]
async fn f01_r29_memory_hog_is_killed() {
    let sandbox = docker_sandbox();
    let mut small = limits(60);
    small.memory_mb = 128;
    let started = Instant::now();
    let result = sandbox
        .run(job(&label(), &["tail", "/dev/zero"], small))
        .await;
    assert_eq!(result.err(), Some(SandboxError::OutOfMemory));
    assert!(started.elapsed() < Duration::from_secs(30));
    let error = SandboxError::OutOfMemory.job_error();
    assert_eq!(error.code, JobCode::InputTooLarge);
    assert!(!error.retryable);
}

#[tokio::test]
async fn f01_r29_fork_bomb_is_contained() {
    let sandbox = docker_sandbox();
    let id = Uuid::now_v7();
    let before = process_count();
    let started = Instant::now();
    let result = sandbox
        .run(job(
            &id.to_string(),
            &["sh", "-c", "f() { f | f & }; f; sleep 30"],
            limits(4),
        ))
        .await;
    assert_eq!(result.err(), Some(SandboxError::Timeout));
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(containers_of(id), 0);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(
        process_count() < before + 40,
        "processes before {before}, after {}",
        process_count()
    );
}

#[tokio::test]
async fn f01_r29_output_over_the_limit_is_stopped() {
    let sandbox = docker_sandbox();
    let id = Uuid::now_v7();
    let mut small = limits(60);
    small.max_output_bytes = 5 * 1024 * 1024;
    let result = sandbox
        .run(job(
            &id.to_string(),
            &[
                "sh",
                "-c",
                "dd if=/dev/zero of=/out/big bs=1M count=400; sleep 20",
            ],
            small,
        ))
        .await;
    assert_eq!(result.err(), Some(SandboxError::OutputTooLarge));
    assert_eq!(containers_of(id), 0);
    assert_eq!(folders_of(&id.to_string()), 0);
    assert_eq!(
        SandboxError::OutputTooLarge.job_error().code,
        JobCode::InputTooLarge
    );
}

#[tokio::test]
async fn f01_r29_one_huge_file_stops_at_the_file_size_limit() {
    let sandbox = docker_sandbox();
    let mut small = limits(60);
    small.max_file_bytes = 1024 * 1024;
    let finished = sandbox
        .run(job(
            &label(),
            &[
                "sh",
                "-c",
                "dd if=/dev/zero of=/out/big bs=1M count=50 2>/dev/null; echo end",
            ],
            small,
        ))
        .await
        .unwrap();
    let size = std::fs::metadata(finished.work.out_dir().join("big"))
        .map(|meta| meta.len())
        .unwrap_or(0);
    assert!(size <= 1024 * 1024, "{size}");
}

#[tokio::test]
async fn f01_r29_input_and_root_are_read_only() {
    let sandbox = docker_sandbox();
    let script = "\
        (echo x > /in/new) 2>/dev/null && echo in_writable >> /out/report; \
        (echo x > /new) 2>/dev/null && echo root_writable >> /out/report; \
        (echo x > /in/source.txt) 2>/dev/null && echo in_overwritten >> /out/report; \
        (echo x > /tmp/ok) 2>/dev/null && echo tmp_ok >> /out/report; \
        echo out_ok >> /out/report; \
        cp /bin/true /tmp/t 2>/dev/null; \
        (/tmp/t) 2>/dev/null && echo tmp_runs >> /out/report; \
        true";
    let finished = sandbox
        .run(job(&label(), &["sh", "-c", script], limits(30)))
        .await
        .unwrap();
    let report = std::fs::read_to_string(finished.work.out_dir().join("report")).unwrap();
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines, ["tmp_ok", "out_ok"], "{report}");
}

#[tokio::test]
async fn f01_r29_container_runs_as_the_host_user_with_no_capabilities() {
    let sandbox = docker_sandbox();
    let finished = sandbox
        .run(job(
            &label(),
            &[
                "sh",
                "-c",
                "id -u; id -g; grep CapEff /proc/self/status; env | grep -c .",
            ],
            limits(30),
        ))
        .await
        .unwrap();
    let meta = std::fs::metadata("/proc/self").unwrap();
    let lines: Vec<&str> = finished.stdout.lines().collect();
    assert_eq!(lines[0], meta.uid().to_string());
    assert_eq!(lines[1], meta.gid().to_string());
    assert_ne!(lines[0], "0");
    assert!(lines[2].ends_with("0000000000000000"), "{}", lines[2]);
}

#[tokio::test]
async fn f01_r29_the_environment_is_empty_but_for_three_values() {
    let sandbox = docker_sandbox();
    let finished = sandbox
        .run(job(&label(), &["env"], limits(30)))
        .await
        .unwrap();
    let mut names: Vec<&str> = finished
        .stdout
        .lines()
        .filter_map(|line| line.split('=').next())
        .collect();
    names.sort_unstable();
    for allowed in [
        "HOME",
        "LANG",
        "PYTHONDONTWRITEBYTECODE",
        "PATH",
        "HOSTNAME",
    ] {
        names.retain(|name| *name != allowed);
    }
    assert!(names.is_empty(), "{names:?}");
}

struct CancelAfter {
    at: Instant,
    seen: AtomicBool,
}

impl Monitor for CancelAfter {
    fn cancelled(&self) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let now = Instant::now() >= self.at;
            if now {
                self.seen.store(true, Ordering::SeqCst);
            }
            now
        })
    }

    fn progress(&self, _percent: u8) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

#[tokio::test]
async fn f01_r29_cancel_kills_the_running_container() {
    let sandbox = docker_sandbox();
    let id = Uuid::now_v7();
    let monitor = Arc::new(CancelAfter {
        at: Instant::now() + Duration::from_secs(1),
        seen: AtomicBool::new(false),
    });
    let started = Instant::now();
    let result = sandbox
        .run(job_with(
            &id.to_string(),
            &["sleep", "60"],
            limits(120),
            monitor.clone(),
        ))
        .await;
    assert_eq!(result.err(), Some(SandboxError::Cancelled));
    assert!(
        started.elapsed() < Duration::from_secs(6),
        "{:?}",
        started.elapsed()
    );
    assert!(monitor.seen.load(Ordering::SeqCst));
    assert_eq!(containers_of(id), 0);
    assert_eq!(folders_of(&id.to_string()), 0);
}

struct Progress(AtomicU32);

impl Monitor for Progress {
    fn cancelled(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }

    fn progress(&self, percent: u8) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.0.fetch_max(u32::from(percent), Ordering::SeqCst);
        })
    }
}

#[tokio::test]
async fn progress_written_by_the_program_reaches_the_monitor() {
    let sandbox = docker_sandbox();
    let monitor = Arc::new(Progress(AtomicU32::new(0)));
    let finished = sandbox
        .run(job_with(
            &label(),
            &["sh", "-c", "echo 42 > /out/progress; sleep 2"],
            limits(30),
            monitor.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(finished.exit_code, 0);
    assert_eq!(monitor.0.load(Ordering::SeqCst), 42);
}

#[tokio::test]
async fn f01_r29_every_path_removes_container_and_temp_dir() {
    let sandbox = docker_sandbox();
    // success and failure
    for command in [["sh", "-c", "true"], ["sh", "-c", "exit 3"]] {
        let id = Uuid::now_v7();
        let finished = sandbox
            .run(job(&id.to_string(), &command, limits(30)))
            .await
            .unwrap();
        assert_eq!(containers_of(id), 0);
        let root = finished.work.root().to_path_buf();
        drop(finished);
        assert!(!root.exists());
        assert_eq!(folders_of(&id.to_string()), 0);
    }
    // timeout
    let id = Uuid::now_v7();
    let result = sandbox
        .run(job(&id.to_string(), &["sleep", "60"], limits(2)))
        .await;
    assert_eq!(result.err(), Some(SandboxError::Timeout));
    assert_eq!(containers_of(id), 0);
    assert_eq!(folders_of(&id.to_string()), 0);
    // the future is dropped in the middle of a run
    let id = Uuid::now_v7();
    let running = sandbox.run(job(&id.to_string(), &["sleep", "60"], limits(120)));
    let outcome = tokio::time::timeout(Duration::from_secs(3), running).await;
    assert!(outcome.is_err(), "the run should still be going");
    assert_eq!(containers_of(id), 0);
    assert_eq!(folders_of(&id.to_string()), 0);
}
