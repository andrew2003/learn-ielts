#![cfg(test)]

mod support;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use ai_media::adapters::AdapterSet;
use ai_media::adapters::object_store::MemoryStore;
use ai_media::config::Config;
use ai_media::handlers::detect_tests::{self, DetectTestsHandler};
use ai_media::handlers::page_split;
use ai_media::lanes;
use ai_media::sandbox::docker::DockerSandbox;
use ai_media::sandbox::fake::{FakeCall, FakeSandbox};
use ai_media::sandbox::{FileSandbox, SandboxError};
use ai_media::scan::{ClamdScanner, ScanState, Scanner};
use ai_media::worker::Registry;
use serde_json::json;
use support::files::{
    builtin_scanner, capture_logs, docker_settings, everything_stored, put_upload, split_input,
    split_registry, split_settings, submit,
};
use support::pdf;
use support::{Api, get};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

/// A sandbox that counts its runs and never starts anything.
fn counting_sandbox(runs: Arc<AtomicU32>) -> Arc<dyn FileSandbox> {
    Arc::new(FakeSandbox::new(move |_call: FakeCall| {
        let runs = runs.clone();
        Box::pin(async move {
            runs.fetch_add(1, Ordering::SeqCst);
            Err(SandboxError::Internal)
        })
    }))
}

async fn failed_with(api: &Api, id: Uuid) -> (String, Option<bool>) {
    assert_eq!(api.state_of(id).await, "failed");
    (
        api.code_of(id).await.unwrap_or_default(),
        api.retryable_of(id).await,
    )
}

#[tokio::test]
async fn f01_r29_object_keys_outside_the_prefix_are_refused() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    let runs = Arc::new(AtomicU32::new(0));
    let bad_keys = [
        format!("uploads/{other}/x"),
        format!("uploads/{user}/../{other}/x"),
        "/x".to_owned(),
        "uploads/".to_owned(),
    ];
    store.insert(&format!("uploads/{other}/x"), pdf::plain(1));
    let mut ids = Vec::new();
    for key in &bad_keys {
        ids.push(
            submit(
                &api,
                page_split::KIND,
                Some(user),
                split_input(Uuid::now_v7(), Uuid::now_v7(), key),
            )
            .await,
        );
    }
    let good = format!("uploads/{user}/{}", Uuid::now_v7());
    ids.push(
        submit(
            &api,
            page_split::KIND,
            None,
            split_input(Uuid::now_v7(), Uuid::now_v7(), &good),
        )
        .await,
    );
    let registry = split_registry(
        store.clone(),
        builtin_scanner(),
        counting_sandbox(runs.clone()),
        split_settings(),
    );
    support::files::run_all(&api, registry).await;
    for id in ids {
        assert_eq!(
            failed_with(&api, id).await,
            ("INPUT_INVALID".to_owned(), Some(false))
        );
    }
    assert!(store.reads().is_empty(), "{:?}", store.reads());
    assert_eq!(runs.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn f01_r29_a_bad_input_is_refused_before_any_read() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let user = Uuid::now_v7();
    let id = submit(
        &api,
        page_split::KIND,
        Some(user),
        json!({"import_id": "x"}),
    )
    .await;
    let registry = split_registry(
        store.clone(),
        builtin_scanner(),
        counting_sandbox(Arc::new(AtomicU32::new(0))),
        split_settings(),
    );
    support::files::run_all(&api, registry).await;
    assert_eq!(
        failed_with(&api, id).await,
        ("INPUT_INVALID".to_owned(), Some(false))
    );
    assert!(store.reads().is_empty());
}

#[tokio::test]
async fn f01_r29_object_read_stops_at_the_size_limit() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let user = Uuid::now_v7();
    let mut settings = split_settings();
    settings.max_pdf_bytes = 1000;
    let mut big = b"%PDF-1.4 ".to_vec();
    big.resize(1001, b'x');
    let key = put_upload(&store, user, big);
    store.lie_about_size(&key, 500);
    let id = submit(
        &api,
        page_split::KIND,
        Some(user),
        split_input(Uuid::now_v7(), Uuid::now_v7(), &key),
    )
    .await;
    let runs = Arc::new(AtomicU32::new(0));
    let registry = split_registry(
        store.clone(),
        builtin_scanner(),
        counting_sandbox(runs.clone()),
        settings,
    );
    support::files::run_all(&api, registry).await;
    assert_eq!(
        failed_with(&api, id).await,
        ("INPUT_TOO_LARGE".to_owned(), Some(false))
    );
    assert!(store.bytes_read() <= 1001, "{}", store.bytes_read());
    assert_eq!(runs.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn f01_r09_a_file_that_is_not_a_pdf_never_reaches_the_sandbox() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let user = Uuid::now_v7();
    let runs = Arc::new(AtomicU32::new(0));
    let mut ids = Vec::new();
    for bytes in [Vec::new(), b"GIF89a....".to_vec(), vec![7u8; 4096]] {
        let key = put_upload(&store, user, bytes);
        ids.push(
            submit(
                &api,
                page_split::KIND,
                Some(user),
                split_input(Uuid::now_v7(), Uuid::now_v7(), &key),
            )
            .await,
        );
    }
    let registry = split_registry(
        store,
        builtin_scanner(),
        counting_sandbox(runs.clone()),
        split_settings(),
    );
    support::files::run_all(&api, registry).await;
    for id in ids {
        assert_eq!(
            failed_with(&api, id).await,
            ("FILE_CORRUPT".to_owned(), Some(false))
        );
    }
    assert_eq!(runs.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn f01_r29_eicar_is_infected_with_the_builtin_scanner() {
    let (logs, _guard) = capture_logs();
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let user = Uuid::now_v7();
    let page = pdf::Page::a4().body(&["A page"]).comment(&pdf::eicar());
    let key = put_upload(&store, user, pdf::build(&[page], false));
    let id = submit(
        &api,
        page_split::KIND,
        Some(user),
        split_input(Uuid::now_v7(), Uuid::now_v7(), &key),
    )
    .await;
    let runs = Arc::new(AtomicU32::new(0));
    let registry = split_registry(
        store,
        builtin_scanner(),
        counting_sandbox(runs.clone()),
        split_settings(),
    );
    support::files::run_all(&api, registry).await;
    assert_eq!(
        failed_with(&api, id).await,
        ("FILE_INFECTED".to_owned(), Some(false))
    );
    assert_eq!(api.column_i32(id, "attempts").await, 1, "no retry");
    assert_eq!(runs.load(Ordering::SeqCst), 0, "the sandbox must not start");
    let stored = everything_stored(&api).await;
    for text in [stored, logs.text()] {
        assert!(!text.to_ascii_uppercase().contains("EICAR"), "{text}");
    }
}

/// A clamd that answers every scan the same way, and checks the framing of the stream.
async fn fake_clamd(answer: Option<&'static [u8]>, expected_len: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut command = [0u8; 10];
                if stream.read_exact(&mut command).await.is_err() {
                    return;
                }
                assert_eq!(&command, b"zINSTREAM\0");
                if answer.is_none() {
                    return;
                }
                let mut total = 0usize;
                loop {
                    let mut length = [0u8; 4];
                    if stream.read_exact(&mut length).await.is_err() {
                        return;
                    }
                    let length = u32::from_be_bytes(length) as usize;
                    if length == 0 {
                        break;
                    }
                    assert!(length <= 64 * 1024);
                    let mut chunk = vec![0u8; length];
                    if stream.read_exact(&mut chunk).await.is_err() {
                        return;
                    }
                    total += length;
                }
                assert_eq!(total, expected_len);
                if let Some(answer) = answer {
                    let _ = stream.write_all(answer).await;
                }
            });
        }
    });
    address
}

#[tokio::test]
async fn f01_r29_clamd_verdicts() {
    let data = vec![b'a'; 150 * 1024];
    let ok = ClamdScanner::new(&fake_clamd(Some(b"stream: OK\0"), data.len()).await);
    assert_eq!(ok.scan(&data).await.unwrap().state, ScanState::Clean);
    let found =
        ClamdScanner::new(&fake_clamd(Some(b"stream: Win.Test.Name FOUND\0"), data.len()).await);
    assert_eq!(found.scan(&data).await.unwrap().state, ScanState::Infected);
    for answer in [
        Some(b"INSTREAM size limit exceeded. ERROR\0".as_slice()),
        None,
    ] {
        let scanner = ClamdScanner::new(&fake_clamd(answer, data.len()).await);
        let error = scanner.scan(&data).await.err().unwrap();
        assert_eq!(error.code.as_str(), "SANDBOX_UNAVAILABLE");
        assert!(error.retryable);
    }
    // Nobody listens.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = closed.local_addr().unwrap().to_string();
    drop(closed);
    let error = ClamdScanner::new(&address).scan(&data).await.err().unwrap();
    assert_eq!(error.code.as_str(), "SANDBOX_UNAVAILABLE");
    // Accepts and never answers.
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = silent.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = silent.accept().await {
            held.push(stream);
        }
    });
    let error = ClamdScanner::new(&address)
        .with_timeout(Duration::from_millis(300))
        .scan(&data)
        .await
        .err()
        .unwrap();
    assert_eq!(error.code.as_str(), "SANDBOX_UNAVAILABLE");
    assert!(error.retryable);
}

fn config(pairs: &[(&str, &str)]) -> Config {
    let mut map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    map.insert(
        "DATABASE_URL".to_owned(),
        "postgres://ai_media:x@127.0.0.1/db".to_owned(),
    );
    Config::from_lookup(&move |name| map.get(name).cloned()).unwrap()
}

#[tokio::test]
async fn f01_r29_scan_required_without_clamd_stops_the_file_lane() {
    let sandbox: Arc<dyn FileSandbox> = counting_sandbox(Arc::new(AtomicU32::new(0)));
    let s3 = [("S3_ENDPOINT", "http://127.0.0.1:1"), ("S3_BUCKET", "b")];
    let store = || {
        Some(Arc::new(MemoryStore::new()) as Arc<dyn ai_media::adapters::object_store::ObjectStore>)
    };
    let build = |extra: &[(&str, &str)]| {
        let mut pairs = s3.to_vec();
        pairs.extend_from_slice(extra);
        lanes::build(
            &config(&pairs),
            store(),
            Arc::new(AdapterSet::fake()),
            sandbox.clone(),
            None,
        )
    };
    let required = build(&[("SCAN_REQUIRED", "1")]);
    assert!(required.file.is_none(), "the file lane must not start");
    let mut general = required.general.kinds();
    general.sort();
    assert_eq!(
        general,
        vec![
            "grammar.exercises".to_owned(),
            "grammar.feedback".to_owned(),
            "import.align".to_owned(),
            detect_tests::KIND.to_owned(),
            "import.ocr".to_owned(),
            "import.page_roles".to_owned(),
            "import.transcript".to_owned(),
            "listening.compose".to_owned(),
            "stt.words".to_owned(),
            "translate.sentences".to_owned(),
            "tts.synthesize".to_owned(),
            "vocab.autofill".to_owned(),
            "vocab.collocations".to_owned(),
            "vocab.sentence_check".to_owned()
        ]
    );
    let with_clamd = build(&[("SCAN_REQUIRED", "1"), ("CLAMD_ADDR", "127.0.0.1:3310")]);
    assert_eq!(
        with_clamd.file.map(|registry| registry.kinds()),
        Some(vec![page_split::KIND.to_owned()])
    );
    let builtin = build(&[]);
    assert!(builtin.file.is_some());
    // No file store: the file lane has none, and the general lane has only the kinds that need no
    // store and no content (translation and composing).
    let none = lanes::build(
        &config(&[]),
        None,
        Arc::new(AdapterSet::fake()),
        sandbox.clone(),
        None,
    );
    assert!(none.file.is_none());
    let mut kinds = none.general.kinds();
    kinds.sort();
    assert_eq!(
        kinds,
        vec![
            "grammar.exercises".to_owned(),
            "grammar.feedback".to_owned(),
            "listening.compose".to_owned(),
            "translate.sentences".to_owned(),
            "vocab.autofill".to_owned(),
            "vocab.collocations".to_owned(),
            "vocab.sentence_check".to_owned()
        ]
    );
}

#[tokio::test]
async fn f01_r29_lanes_keep_their_kinds_apart() {
    let sandbox: Arc<dyn FileSandbox> = counting_sandbox(Arc::new(AtomicU32::new(0)));
    let lanes = lanes::build(
        &config(&[("S3_ENDPOINT", "http://127.0.0.1:1"), ("S3_BUCKET", "b")]),
        Some(Arc::new(MemoryStore::new())),
        Arc::new(AdapterSet::fake()),
        sandbox,
        None,
    );
    let file = lanes
        .file
        .map(|registry| registry.kinds())
        .unwrap_or_default();
    assert_eq!(file, vec!["import.page_split".to_owned()]);
    assert!(
        !lanes
            .general
            .kinds()
            .contains(&"import.page_split".to_owned())
    );
}

#[tokio::test]
async fn f01_r29_file_lane_does_not_block_ai_jobs() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let user = Uuid::now_v7();
    let release = Arc::new(tokio::sync::Notify::new());
    let entered = Arc::new(tokio::sync::Notify::new());
    let slow: Arc<dyn FileSandbox> = {
        let (release, entered) = (release.clone(), entered.clone());
        Arc::new(FakeSandbox::new(move |_call: FakeCall| {
            let (release, entered) = (release.clone(), entered.clone());
            Box::pin(async move {
                entered.notify_one();
                release.notified().await;
                Err(SandboxError::Internal)
            })
        }))
    };
    let key = put_upload(&store, user, pdf::plain(1));
    let file_job = submit(
        &api,
        page_split::KIND,
        Some(user),
        split_input(Uuid::now_v7(), Uuid::now_v7(), &key),
    )
    .await;
    let import = Uuid::now_v7();
    let image_key = format!("imports/{user}/{import}/{}/p001.jpg", Uuid::now_v7());
    store.insert(&image_key, vec![0xff, 0xd8, 0xff, 0xe0, 1, 2, 3]);
    let detect_job = submit(
        &api,
        detect_tests::KIND,
        Some(user),
        json!({"import_id": import,
               "pages": [{"pdf_page": 1, "image_key": image_key}],
               "page_map": []}),
    )
    .await;
    let file_worker = api.worker(split_registry(
        store.clone(),
        builtin_scanner(),
        slow,
        split_settings(),
    ));
    let running = tokio::spawn(async move { file_worker.run_once().await });
    entered.notified().await;
    let general = Registry::new().with(
        detect_tests::KIND,
        Arc::new(DetectTestsHandler::new(
            store.clone(),
            Arc::new(AdapterSet::fake()),
        )),
    );
    let ran = api.drain(&api.worker(general)).await;
    assert_eq!(ran, 1);
    assert_eq!(api.state_of(detect_job).await, "succeeded");
    assert_eq!(api.state_of(file_job).await, "running");
    release.notify_one();
    running.await.unwrap().unwrap();
}

#[tokio::test]
async fn f01_r29_missing_docker_is_retryable_and_service_lives() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let user = Uuid::now_v7();
    let base = std::env::temp_dir().join(format!("lis-missing-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&base).unwrap();
    let sandbox = Arc::new(DockerSandbox::new(docker_settings(
        "/nonexistent/docker",
        base.clone(),
    )));
    let key = put_upload(&store, user, pdf::plain(1));
    let id = submit(
        &api,
        page_split::KIND,
        Some(user),
        split_input(Uuid::now_v7(), Uuid::now_v7(), &key),
    )
    .await;
    let registry = split_registry(store.clone(), builtin_scanner(), sandbox, split_settings());
    support::files::run_all(&api, registry).await;
    assert_eq!(
        failed_with(&api, id).await,
        ("SANDBOX_UNAVAILABLE".to_owned(), Some(true))
    );
    assert_eq!(api.column_i32(id, "attempts").await, 3);
    assert_eq!(
        std::fs::read_dir(&base).unwrap().count(),
        0,
        "no temp folder left"
    );
    let health = api.send(get("/health")).await;
    assert_eq!(health.status, 200);
    // A job of the general lane still runs.
    let import = Uuid::now_v7();
    let image_key = format!("imports/{user}/{import}/{}/p001.jpg", Uuid::now_v7());
    store.insert(&image_key, vec![0xff, 0xd8, 0xff, 1]);
    let detect = submit(
        &api,
        detect_tests::KIND,
        Some(user),
        json!({"import_id": import,
               "pages": [{"pdf_page": 1, "image_key": image_key}],
               "page_map": []}),
    )
    .await;
    let general = Registry::new().with(
        detect_tests::KIND,
        Arc::new(DetectTestsHandler::new(store, Arc::new(AdapterSet::fake()))),
    );
    support::files::run_all(&api, general).await;
    assert_eq!(api.state_of(detect).await, "succeeded");
    let _ = std::fs::remove_dir_all(&base);
}
