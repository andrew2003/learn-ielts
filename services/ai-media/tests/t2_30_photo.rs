#![cfg(test)]
// Photos and text layers through the real sandbox. Needs Docker. Run with:
// flock /tmp/learn-ielts-docker-tests.lock cargo test -p ai-media --test t2_30_photo -- --test-threads=1

mod support;

use std::sync::Arc;
use std::time::Duration;

use ai_media::adapters::object_store::MemoryStore;
use ai_media::handlers::page_split;
use ai_media::sandbox::{
    FileSandbox, InputFile, NoMonitor, SandboxJob, SandboxLimits, SandboxOutput,
};
use serde_json::Value;
use support::Api;
use support::files::{
    builtin_scanner, docker_sandbox, put_upload, result_of, split_input, split_registry,
    split_settings, submit,
};
use support::pdf::{self, Page};
use uuid::Uuid;

const TOOL: &str = "python3 /opt/file-tool/file_tool.py";

async fn sandbox_sh(script: &str, inputs: Vec<InputFile>) -> SandboxOutput {
    docker_sandbox()
        .run(SandboxJob {
            label: Uuid::now_v7().to_string(),
            command: vec!["sh".to_owned(), "-c".to_owned(), script.to_owned()],
            inputs,
            limits: SandboxLimits {
                memory_mb: 1024,
                cpus: 2.0,
                pids: 128,
                max_output_bytes: 1 << 30,
                max_file_bytes: 1 << 27,
                deadline: Duration::from_secs(120),
            },
            monitor: Arc::new(NoMonitor),
        })
        .await
        .unwrap()
}

fn paragraphs() -> Vec<String> {
    [
        "The city library opens at nine on weekdays and closes at five in the evening.",
        "Visitors who wish to borrow books must show a valid card at the main desk.",
        "Students may use the reading room on the second floor until late at night.",
        "A quiet area is reserved for those who are preparing for their final exams.",
        "Please return any borrowed material within three weeks to avoid a small fine.",
        "The new exhibition about local history will begin next month in the gallery.",
        "Guided tours take about forty minutes and start from the entrance hall.",
        "Children under twelve should always be accompanied by an adult during the visit.",
        "There is a cafe near the garden where you can buy sandwiches and hot drinks.",
        "Wireless internet is free for members, but the password changes every week.",
        "If you lose your card, telephone the office as soon as possible to report it.",
        "Volunteers are needed to help with the summer reading programme for young people.",
        "The committee considered the proposal at length and agreed to meet again soon.",
        "Several members suggested that the opening hours should be extended at weekends.",
        "The treasurer reported that the budget for next year was larger than expected.",
        "Parking is available behind the building, although spaces are limited on Saturdays.",
        "The lecture on climate and agriculture attracted a large and attentive audience.",
        "After the talk, the speaker answered questions about water use in dry regions.",
        "Another meeting will be held in the spring to discuss the results of the survey.",
        "Participants are asked to complete the form and hand it to a member of staff.",
    ]
    .iter()
    .map(|line| (*line).to_owned())
    .collect()
}

fn text_pdf() -> Vec<u8> {
    let lines = paragraphs();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    pdf::build(&[Page::a4().body(&refs)], false)
}

/// Renders the page of a PDF as a PNG turned `clockwise` degrees, then runs the photo tool on it.
async fn tool_on_turned_page(clockwise: u32) -> (SandboxOutput, Value) {
    let script = format!(
        "pdftoppm -r 150 -png -singlefile /in/source.pdf /tmp/page && \
         python3 -c \"from PIL import Image; im = Image.open('/tmp/page.png'); \
         im.rotate(-{clockwise}, expand=True).save('/tmp/photo.png')\" && \
         {TOOL} image --image /tmp/photo.png --out /out --deadline-secs 100"
    );
    let finished = sandbox_sh(
        &script,
        vec![InputFile {
            name: "source.pdf".to_owned(),
            bytes: text_pdf(),
        }],
    )
    .await;
    let result = std::fs::read_to_string(finished.work.out_dir().join("result.json"))
        .unwrap_or_else(|_| String::from("null"));
    (
        finished,
        serde_json::from_str(&result).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn f13_r09_turned_photo_is_straightened_by_the_page_orientation() {
    for (clockwise, expected) in [(0u32, 0u64), (90, 270), (180, 180), (270, 90)] {
        let (finished, result) = tool_on_turned_page(clockwise).await;
        assert_eq!(finished.exit_code, 0, "{clockwise}: {}", finished.stdout);
        let page = &result["pages"][0];
        assert_eq!(result["pages_total"], 1, "{clockwise}");
        assert_eq!(page["rotation"], expected, "{clockwise}: {result}");
        assert_eq!(page["rotation_unsure"], false, "{clockwise}: {result}");
        assert_eq!(page["has_text"], false);
        let image = std::fs::read(finished.work.out_dir().join("p001.jpg")).unwrap();
        assert_eq!(&image[..3], &[0xff, 0xd8, 0xff]);
    }
}

#[tokio::test]
async fn f13_r09_a_photo_with_nothing_to_read_stays_as_it_is_and_says_so() {
    let finished = sandbox_sh(
        "python3 -c \"from PIL import Image; Image.new('RGB', (900, 700), (250, 250, 250)).save('/tmp/blank.png')\" && \
         python3 /opt/file-tool/file_tool.py image --image /tmp/blank.png --out /out --deadline-secs 100",
        vec![],
    )
    .await;
    assert_eq!(finished.exit_code, 0, "{}", finished.stdout);
    let result: Value = serde_json::from_str(
        &std::fs::read_to_string(finished.work.out_dir().join("result.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(result["pages"][0]["rotation"], 0);
    assert_eq!(result["pages"][0]["rotation_unsure"], true);
}

#[tokio::test]
async fn f13_r09_exif_orientation_wins_over_the_page_orientation() {
    let finished = sandbox_sh(
        "python3 -c \"from PIL import Image; im = Image.new('RGB', (900, 700), (250, 250, 250)); \
         e = Image.Exif(); e[0x0112] = 6; im.save('/tmp/exif.jpg', exif=e.tobytes())\" && \
         python3 /opt/file-tool/file_tool.py image --image /tmp/exif.jpg --out /out --deadline-secs 100",
        vec![],
    )
    .await;
    assert_eq!(finished.exit_code, 0, "{}", finished.stdout);
    let result: Value = serde_json::from_str(
        &std::fs::read_to_string(finished.work.out_dir().join("result.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(result["pages"][0]["rotation"], 90);
    assert_eq!(result["pages"][0]["rotation_unsure"], false);
}

/// PNG, JPEG and WebP photos of a text page, made inside the sandbox.
async fn photos() -> Vec<(&'static str, Vec<u8>)> {
    let finished = sandbox_sh(
        "pdftoppm -r 150 -png -singlefile /in/source.pdf /tmp/page && \
         python3 -c \"from PIL import Image; im = Image.open('/tmp/page.png').convert('RGB'); \
         im.save('/out/a.png'); im.save('/out/a.jpg', quality=90); im.save('/out/a.webp')\"",
        vec![InputFile {
            name: "source.pdf".to_owned(),
            bytes: text_pdf(),
        }],
    )
    .await;
    assert_eq!(finished.exit_code, 0, "{}", finished.stdout);
    ["png", "jpg", "webp"]
        .into_iter()
        .map(|extension| {
            let bytes =
                std::fs::read(finished.work.out_dir().join(format!("a.{extension}"))).unwrap();
            (extension, bytes)
        })
        .collect()
}

struct Split {
    api: Api,
    store: Arc<MemoryStore>,
    user: Uuid,
    import: Uuid,
    file: Uuid,
    id: Uuid,
}

async fn split(bytes: Vec<u8>) -> Split {
    let api = Api::new().await;
    let store = Arc::new(MemoryStore::new());
    let user = Uuid::now_v7();
    let key = put_upload(&store, user, bytes);
    let (import, file) = (Uuid::now_v7(), Uuid::now_v7());
    let id = submit(
        &api,
        page_split::KIND,
        Some(user),
        split_input(import, file, &key),
    )
    .await;
    let registry = split_registry(
        store.clone(),
        builtin_scanner(),
        docker_sandbox(),
        split_settings(),
    );
    support::files::run_all(&api, registry).await;
    Split {
        api,
        store,
        user,
        import,
        file,
        id,
    }
}

impl Split {
    fn key(&self, name: &str) -> String {
        format!("imports/{}/{}/{}/{name}", self.user, self.import, self.file)
    }
}

#[tokio::test]
async fn f01_r02_photo_enters_the_pipeline_as_one_page() {
    for (extension, bytes) in photos().await {
        let run = split(bytes).await;
        assert_eq!(run.api.state_of(run.id).await, "succeeded", "{extension}");
        let output = result_of(&run.api, run.id).await["output"].clone();
        assert_eq!(output["pages_total"], 1, "{extension}");
        let page = &output["pages"][0];
        assert_eq!(page["n"], 1);
        assert_eq!(page["has_text"], false, "{extension}");
        assert_eq!(page["clean"], false);
        assert!(page["rotation"].is_u64() && page["rotation_unsure"].is_boolean());
        assert_eq!(page["number_source"], "none");
        let image = run.store.contents(&run.key("p001.jpg")).unwrap();
        assert_eq!(&image[..3], &[0xff, 0xd8, 0xff], "{extension}");
        assert!(run.store.contents(&run.key("p001.txt")).is_none());
    }
}

#[tokio::test]
async fn f01_r02_a_file_that_only_looks_like_an_image_is_unreadable() {
    let mut fake_png = b"\x89PNG\r\n\x1a\n".to_vec();
    fake_png.extend_from_slice(&[7u8; 4000]);
    let mut fake_jpeg = vec![0xff, 0xd8, 0xff, 0xe0];
    fake_jpeg.extend_from_slice(&[9u8; 4000]);
    let tiny = {
        let finished = sandbox_sh(
            "python3 -c \"from PIL import Image; Image.new('RGB', (100, 100), (255, 255, 255)).save('/out/t.png')\"",
            vec![],
        )
        .await;
        std::fs::read(finished.work.out_dir().join("t.png")).unwrap()
    };
    for bytes in [fake_png, fake_jpeg, tiny] {
        let run = split(bytes).await;
        assert_eq!(run.api.state_of(run.id).await, "failed");
        assert_eq!(
            run.api.code_of(run.id).await.as_deref(),
            Some("IMAGE_UNREADABLE")
        );
        assert_eq!(run.api.retryable_of(run.id).await, Some(false));
        assert_eq!(run.api.column_i32(run.id, "attempts").await, 1);
    }
}

#[tokio::test]
async fn f01_r25_a_page_with_a_text_layer_gets_its_text_stored_beside_the_image() {
    let run = split(text_pdf()).await;
    assert_eq!(run.api.state_of(run.id).await, "succeeded");
    let output = result_of(&run.api, run.id).await["output"].clone();
    assert_eq!(output["pages"][0]["has_text"], true);
    let text = String::from_utf8(run.store.contents(&run.key("p001.txt")).unwrap()).unwrap();
    assert!(text.contains("considered the proposal at length"), "{text}");
    assert!(text.len() <= 100 * 1024);
    let stored = support::files::everything_stored(&run.api).await;
    assert!(!stored.contains("considered the proposal"));
}

#[tokio::test]
async fn f01_r25_a_page_without_a_text_layer_has_no_text_object() {
    let run = split(pdf::build(
        &[Page::a4().rect(100.0, 100.0, 200.0, 200.0)],
        false,
    ))
    .await;
    assert_eq!(run.api.state_of(run.id).await, "succeeded");
    let output = result_of(&run.api, run.id).await["output"].clone();
    assert_eq!(output["pages"][0]["has_text"], false);
    assert!(run.store.contents(&run.key("p001.txt")).is_none());
}
