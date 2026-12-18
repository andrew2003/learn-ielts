//! The `learning-grammar` command: exit codes and what it prints.

#![cfg(test)]

use std::process::{Command, Output};

use crate::support::Db;
use crate::support::grammar_files::{self as files, Content};

use common::db::{Service, ServiceCredential};
use serde_json::json;

const EXE: &str = env!("CARGO_BIN_EXE_learning-grammar");

fn run(args: &[&str], database: Option<&str>) -> Output {
    let mut command = Command::new(EXE);
    command
        .args(args)
        .env_remove("DATABASE_URL")
        .env_remove("DATABASE_ADMIN_URL");
    if let Some(url) = database {
        command.env("DATABASE_URL", url);
    }
    command.output().unwrap()
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn f08_r02_cli_check_prints_file_line_and_place_and_exits_1() {
    let content = Content::standard(&["GR-1-01"]);
    let path = content.path().to_str().unwrap();
    let good = run(&["check", path], None);
    assert_eq!(good.status.code(), Some(0));
    assert_eq!(out(&good), "ok: 1 topics in the map, 1 lesson files\n");

    content.edit("topics/GR-1-01.json", |v| {
        v["sources"][0]["url"] = json!("http://x.org")
    });
    let line = content.line_of("topics/GR-1-01.json", "http://x.org", 1);
    let bad = run(&["check", path], None);
    assert_eq!(bad.status.code(), Some(1));
    assert_eq!(
        out(&bad),
        format!("topics/GR-1-01.json:{line}: sources[0].url: must be an https link\n")
    );

    let load = run(&["load", path], None);
    assert_eq!(load.status.code(), Some(1));
    assert_eq!(out(&load), out(&bad));
    assert!(load.stderr.is_empty());

    assert_eq!(
        run(&["publish", "--batch", "b"], None).status.code(),
        Some(2)
    );
    assert_eq!(run(&["publish", "GR-1-01"], None).status.code(), Some(2));
    assert_eq!(run(&[], None).status.code(), Some(2));
    assert_eq!(run(&["status", "extra"], None).status.code(), Some(2));
}

#[tokio::test]
async fn f08_r02_cli_load_publish_and_status_print_counts_only() {
    let db = Db::new().await;
    let credential = ServiceCredential::development(Service::Learning);
    let url = db
        .db
        .url_for(Service::Learning.account(), &credential.password);
    let content = Content::standard(&["GR-1-01"]);
    content.write("reviews/GR-1-01-v1.json", &json!({"rubric": "test"}));
    let path = content.path().to_str().unwrap().to_owned();

    let loaded = tokio::task::spawn_blocking({
        let (url, path) = (url.clone(), path.clone());
        move || run(&["load", &path], Some(&url))
    })
    .await
    .unwrap();
    assert_eq!(
        loaded.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&loaded.stderr)
    );
    assert_eq!(
        out(&loaded),
        "topics 1\nlessons new 1 unchanged 0 checked 1\nexercises new 12 unchanged 0\n"
    );
    let published = tokio::task::spawn_blocking({
        let url = url.clone();
        move || run(&["publish", "--batch", "wave1", "GR-1-01"], Some(&url))
    })
    .await
    .unwrap();
    assert_eq!(out(&published), "published 1 topics in batch wave1\n");
    let status = tokio::task::spawn_blocking(move || run(&["status"], Some(&url)))
        .await
        .unwrap();
    let text = out(&status);
    assert_eq!(text, "GR-1-01 v1 published exercises=12 batch=wave1\n");
    assert!(!text.contains("She") && !text.contains("goes"));
    let _ = files::KINDS;
}
