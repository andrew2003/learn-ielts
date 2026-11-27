#![cfg(test)]
// Needs Docker. Alone in its file because it removes every labelled container that is old enough.
// Run with: flock /tmp/learn-ielts-docker-tests.lock cargo test -p ai-media --test t1_32_reaper

mod support;

use std::process::Command;
use std::time::Duration;

use support::files::{IMAGE, docker_sandbox, ensure_image};
use uuid::Uuid;

fn create(name: &str, labelled: bool) {
    ensure_image();
    let mut args = vec!["create", "--name", name];
    if labelled {
        args.extend(["--label", "learn-ielts.sandbox=1"]);
    }
    args.extend([IMAGE, "sleep", "1"]);
    let out = Command::new("docker").args(&args).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn exists(name: &str) -> bool {
    Command::new("docker")
        .args(["inspect", name])
        .output()
        .unwrap()
        .status
        .success()
}

fn remove(name: &str) {
    let _ = Command::new("docker").args(["rm", "-f", name]).output();
}

#[tokio::test]
async fn f01_r29_startup_reaper_removes_labelled_containers() {
    let sandbox = docker_sandbox();
    let marked = format!("lis-reap-{}", Uuid::now_v7().simple());
    let plain = format!("reap-plain-{}", Uuid::now_v7().simple());
    create(&marked, true);
    create(&plain, false);

    // A container younger than the limit may belong to another running copy: it stays.
    let removed = sandbox.reap_leftovers(Duration::from_secs(3600)).await;
    assert_eq!(removed, 0);
    assert!(exists(&marked));

    tokio::time::sleep(Duration::from_millis(1100)).await;
    let removed = sandbox.reap_leftovers(Duration::from_secs(1)).await;
    assert_eq!(removed, 1);
    assert!(!exists(&marked), "the labelled container is still there");
    assert!(
        exists(&plain),
        "an unlabelled container must not be touched"
    );
    remove(&plain);
}
