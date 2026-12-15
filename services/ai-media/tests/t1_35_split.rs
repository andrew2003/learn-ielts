#![cfg(test)]
// Needs Docker. Run with: flock /tmp/learn-ielts-docker-tests.lock cargo test -p ai-media --test t1_35_split -- --test-threads=1

mod support;

use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_media::adapters::object_store::MemoryStore;
use ai_media::handlers::page_split::{self, PageSplitSettings};
use ai_media::sandbox::{FileSandbox, InputFile, NoMonitor, SandboxJob, SandboxLimits};
use serde_json::Value;
use support::files::{
    builtin_scanner, capture_logs, docker_sandbox, everything_stored, put_upload, result_of,
    split_input, split_registry, split_settings, submit,
};
use support::pdf::{self, Page};
use support::{Api, get};
use uuid::Uuid;

struct Run {
    id: Uuid,
    import: Uuid,
    file: Uuid,
    user: Uuid,
}

async fn split_with(
    api: &Api,
    store: &Arc<MemoryStore>,
    user: Uuid,
    bytes: Vec<u8>,
    settings: PageSplitSettings,
) -> Run {
    let key = put_upload(store, user, bytes);
    let (import, file) = (Uuid::now_v7(), Uuid::now_v7());
    let id = submit(
        api,
        page_split::KIND,
        Some(user),
        split_input(import, file, &key),
    )
    .await;
    let registry = split_registry(store.clone(), builtin_scanner(), docker_sandbox(), settings);
    support::files::run_all(api, registry).await;
    Run {
        id,
        import,
        file,
        user,
    }
}

async fn split(api: &Api, store: &Arc<MemoryStore>, bytes: Vec<u8>) -> Run {
    split_with(api, store, Uuid::now_v7(), bytes, split_settings()).await
}

async fn output_of(api: &Api, run: &Run) -> Value {
    result_of(api, run.id).await["output"].clone()
}

fn key(run: &Run, name: &str) -> String {
    format!("imports/{}/{}/{}/{name}", run.user, run.import, run.file)
}

async fn failed(api: &Api, run: &Run) -> (String, Option<bool>) {
    assert_eq!(api.state_of(run.id).await, "failed");
    (
        api.code_of(run.id).await.unwrap_or_default(),
        api.retryable_of(run.id).await,
    )
}

fn numbered(numbers: &[&str]) -> Vec<u8> {
    let pages: Vec<Page> = numbers
        .iter()
        .map(|number| {
            let page = Page::a4().body(&[
                "The committee considered the proposal at length and",
                "agreed to meet again before the end of the term.",
            ]);
            if number.is_empty() {
                page
            } else {
                page.number_at_bottom(number)
            }
        })
        .collect();
    pdf::build(&pages, false)
}

#[tokio::test]
async fn f01_r16_printed_ten_on_pdf_page_three() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let run = split(&api, &store, numbered(&["8", "9", "10"])).await;
    let output = output_of(&api, &run).await;
    assert_eq!(output["pages_total"], 3);
    let pages = output["pages"].as_array().unwrap();
    assert_eq!(pages[2]["n"], 3);
    assert_eq!(pages[2]["printed"], "10");
    assert_eq!(pages[2]["number_source"], "read");
    assert_eq!(pages[0]["printed"], "8");
    assert_eq!(pages[1]["printed"], "9");
    assert_eq!(output["scan"]["state"], "unscanned");
    assert_eq!(output["scan"]["engine"], "builtin");
    assert!(pages.iter().all(|page| page["has_text"] == true));
    for page in 1..=3 {
        let image = store
            .contents(&key(&run, &format!("p{page:03}.jpg")))
            .unwrap();
        assert_eq!(&image[..3], &[0xff, 0xd8, 0xff]);
    }
    let meta = &result_of(&api, run.id).await["meta"];
    assert_eq!(meta["provider"], "sandbox");
    assert_eq!(meta["model"], "file-sandbox:1");
}

#[tokio::test]
async fn f01_r16_unreadable_number_is_inferred_between_neighbours() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let run = split(&api, &store, numbered(&["", "", "5", "", "7", "", "20"])).await;
    let output = output_of(&api, &run).await;
    let pages = output["pages"].as_array().unwrap();
    assert_eq!(pages[3]["printed"], "6");
    assert_eq!(pages[3]["number_source"], "inferred");
    for index in [0, 1] {
        assert_eq!(pages[index]["number_source"], "none", "{index}");
        assert_eq!(pages[index]["printed"], Value::Null);
    }
    // Pages 5 and 7 are 2 apart in the PDF but 13 apart in print: nothing is inferred between.
    assert_eq!(pages[5]["number_source"], "none");
    let warnings = result_of(&api, run.id).await["warnings"].clone();
    let paths: Vec<&str> = warnings
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["pages[5].printed"], "{warnings}");
    assert_eq!(warnings[0]["code"], "NUMBER_UNREADABLE");
}

#[tokio::test]
async fn f01_r09_corrupt_pdf_fails_clearly_and_service_survives() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let good = numbered(&["1", "2"]);
    let mut garbage = b"%PDF-1.4\n".to_vec();
    garbage.extend((0..4000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8));
    let cases = [
        good[..good.len() / 3].to_vec(),
        garbage,
        pdf::build(&[Page::a4().body(&["secret"])], true),
    ];
    for bytes in cases {
        let run = split(&api, &store, bytes).await;
        assert_eq!(
            failed(&api, &run).await,
            ("FILE_CORRUPT".to_owned(), Some(false))
        );
        assert_eq!(api.column_i32(run.id, "attempts").await, 1, "no retry");
    }
    assert_eq!(api.send(get("/health")).await.status, 200);
    let run = split(&api, &store, good).await;
    assert_eq!(api.state_of(run.id).await, "succeeded");
}

#[tokio::test]
async fn f01_r09_bloated_pdfs_stop_inside_the_limits() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let started = Instant::now();
    let many = split(&api, &store, pdf::plain(2000)).await;
    let wide = split(
        &api,
        &store,
        pdf::build(&[Page::sized(200_000.0, 200_000.0).body(&["huge"])], false),
    )
    .await;
    let mut settings = split_settings();
    settings.max_pdf_bytes = 1_048_576;
    let padded = Page::a4().comment(&"x".repeat(1_500_000));
    let heavy = split_with(
        &api,
        &store,
        Uuid::now_v7(),
        pdf::build(&[padded], false),
        settings,
    )
    .await;
    for run in [&many, &wide, &heavy] {
        assert_eq!(
            failed(&api, run).await,
            ("INPUT_TOO_LARGE".to_owned(), Some(false))
        );
        assert_eq!(api.column_i32(run.id, "attempts").await, 1);
    }
    assert!(
        started.elapsed() < Duration::from_secs(90),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(api.send(get("/health")).await.status, 200);
    assert!(
        store.puts().is_empty(),
        "nothing is uploaded for a refused file"
    );
}

fn drawn_qr(url: &str) -> Vec<u8> {
    let (page, _) = Page::a4()
        .body(&["Scan the code for the audio files."])
        .number_at_bottom("12")
        .qr(url, 200.0, 400.0, 4.0);
    pdf::build(&[page], false)
}

#[tokio::test]
async fn f01_r16_qr_link_is_never_opened() {
    let (logs, _guard) = capture_logs();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let url = format!("http://127.0.0.1:{port}/hit");
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let run = split(&api, &store, drawn_qr(&url)).await;
    assert_eq!(api.state_of(run.id).await, "succeeded");
    assert!(listener.accept().is_err(), "somebody opened the link");
    let output = output_of(&api, &run).await;
    assert_eq!(output["pages"][0]["qr"].as_array().unwrap().len(), 1);
    let stored = everything_stored(&api).await;
    let names = store.keys().join(" ");
    for text in [stored, logs.text(), names, output.to_string()] {
        assert!(
            !text.contains("/hit") && !text.contains(&format!("{port}")),
            "{text}"
        );
    }
}

#[tokio::test]
async fn f01_r16_qr_region_is_white_in_the_clean_copy_and_the_original_is_kept() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let bytes = drawn_qr("https://example.invalid/audio");
    let run = split(&api, &store, bytes.clone()).await;
    let output = output_of(&api, &run).await;
    let page = &output["pages"][0];
    assert_eq!(page["clean"], true);
    let boxes = page["qr"].as_array().unwrap();
    assert_eq!(boxes.len(), 1);
    let (x, y, w, h) = (
        boxes[0]["x"].as_u64().unwrap(),
        boxes[0]["y"].as_u64().unwrap(),
        boxes[0]["w"].as_u64().unwrap(),
        boxes[0]["h"].as_u64().unwrap(),
    );
    assert!(w > 0 && h > 0 && x + w <= 1000 && y + h <= 1000);

    let clean = store.contents(&key(&run, "p001c.png")).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(clean))
        .read_info()
        .unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    let (width, height) = (info.width as usize, info.height as usize);
    let x0 = x as usize * width / 1000;
    let y0 = y as usize * height / 1000;
    let x1 = ((x + w) as usize * width).div_ceil(1000).min(width);
    let y1 = ((y + h) as usize * height).div_ceil(1000).min(height);
    for row in y0..y1 {
        for column in x0..x1 {
            let at = (row * width + column) * 3;
            assert_eq!(
                &buffer[at..at + 3],
                &[255, 255, 255],
                "pixel {column},{row}"
            );
        }
    }
    // Outside the box the page keeps its dark pixels (the number and the text).
    let dark = buffer
        .chunks(3)
        .enumerate()
        .filter(|(index, pixel)| {
            let (column, row) = (index % width, index / width);
            let inside = (x0..x1).contains(&column) && (y0..y1).contains(&row);
            !inside && pixel[0] < 100
        })
        .count();
    assert!(dark > 100, "the rest of the page was lost: {dark}");

    // The original is what a plain render of the page gives.
    let reference = docker_sandbox()
        .run(SandboxJob {
            label: Uuid::now_v7().to_string(),
            command: [
                "pdftoppm",
                "-r",
                "150",
                "-jpeg",
                "-jpegopt",
                "quality=85",
                "-singlefile",
                "/in/source.pdf",
                "/out/ref",
            ]
            .iter()
            .map(|part| (*part).to_owned())
            .collect(),
            inputs: vec![InputFile {
                name: "source.pdf".to_owned(),
                bytes,
            }],
            limits: SandboxLimits {
                memory_mb: 512,
                cpus: 1.0,
                pids: 64,
                max_output_bytes: 64 << 20,
                max_file_bytes: 64 << 20,
                deadline: Duration::from_secs(60),
            },
            monitor: Arc::new(NoMonitor),
        })
        .await
        .unwrap();
    let expected = std::fs::read(reference.work.out_dir().join("ref.jpg")).unwrap();
    assert_eq!(store.contents(&key(&run, "p001.jpg")).unwrap(), expected);
}

#[tokio::test]
async fn f01_r25_split_output_has_no_page_text() {
    let (logs, _guard) = capture_logs();
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let page = Page::a4()
        .body(&["ONLY-IN-THE-PAGE-4711 is the sentence of this page."])
        .number_at_bottom("4");
    let run = split(&api, &store, pdf::build(&[page], false)).await;
    assert_eq!(api.state_of(run.id).await, "succeeded");
    let stored = everything_stored(&api).await;
    for text in [stored, logs.text(), store.keys().join(" ")] {
        assert!(!text.contains("ONLY-IN-THE-PAGE"), "{text}");
    }
}

#[tokio::test]
async fn f01_r09_split_is_repeatable_and_two_pdfs_do_not_mix() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let bytes = numbered(&["3", "4"]);
    let (import, file) = (Uuid::now_v7(), Uuid::now_v7());
    let upload = put_upload(&store, a, bytes);
    let input = split_input(import, file, &upload);
    let first = submit(&api, page_split::KIND, Some(a), input.clone()).await;
    let second = submit(&api, page_split::KIND, Some(a), input).await;
    let upload_b = put_upload(&store, b, numbered(&["1"]));
    let other = submit(
        &api,
        page_split::KIND,
        Some(b),
        split_input(Uuid::now_v7(), Uuid::now_v7(), &upload_b),
    )
    .await;
    let registry = split_registry(
        store.clone(),
        builtin_scanner(),
        docker_sandbox(),
        split_settings(),
    );
    support::files::run_all(&api, registry).await;
    for id in [first, second, other] {
        assert_eq!(api.state_of(id).await, "succeeded");
    }
    let first_out = result_of(&api, first).await["output"].clone();
    let second_out = result_of(&api, second).await["output"].clone();
    assert_eq!(first_out, second_out);
    let prefix_a = format!("imports/{a}/");
    let prefix_b = format!("imports/{b}/");
    let puts = store.puts();
    assert!(
        puts.iter()
            .all(|k| k.starts_with(&prefix_a) || k.starts_with(&prefix_b))
    );
    let mut seen_a: Vec<&String> = puts.iter().filter(|k| k.starts_with(&prefix_a)).collect();
    seen_a.sort();
    seen_a.dedup();
    assert_eq!(
        seen_a.len(),
        4,
        "the same job twice writes the same keys: two images and two text layers"
    );
    assert_eq!(puts.iter().filter(|k| k.starts_with(&prefix_b)).count(), 2);
    assert!(
        puts.iter()
            .filter(|k| k.starts_with(&prefix_b))
            .all(|k| !k.contains(&import.to_string()))
    );
}

#[tokio::test]
async fn f01_r16_a_qr_code_in_the_margin_is_not_read_as_a_page_number() {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let (page, _) = Page::a4()
        .body(&["A page with a code in the top margin."])
        .qr("https://example.invalid/a", 480.0, 770.0, 2.5);
    let run = split(&api, &store, pdf::build(&[page], false)).await;
    let output = output_of(&api, &run).await;
    let page = &output["pages"][0];
    assert_eq!(page["qr"].as_array().unwrap().len(), 1, "{page}");
    assert_eq!(page["printed"], Value::Null);
    assert_eq!(page["number_source"], "none");
}
