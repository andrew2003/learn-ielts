#![cfg(test)]
// The tool as the sandbox runs it, without a job around it. Needs Docker. Run with:
// flock /tmp/learn-ielts-docker-tests.lock cargo test -p ai-media --test t1_35_tool

mod support;

use std::sync::Arc;
use std::time::Duration;

use ai_media::sandbox::{
    FileSandbox, InputFile, NoMonitor, SandboxJob, SandboxLimits, SandboxOutput,
};
use support::files::docker_sandbox;
use support::pdf::{self, Page};
use uuid::Uuid;

async fn run_tool(pdf: Option<Vec<u8>>, args: &[&str]) -> SandboxOutput {
    let mut command: Vec<String> = ["python3", "/opt/file-tool/file_tool.py"]
        .iter()
        .map(|part| (*part).to_owned())
        .collect();
    command.extend(args.iter().map(|part| (*part).to_owned()));
    docker_sandbox()
        .run(SandboxJob {
            label: Uuid::now_v7().to_string(),
            command,
            inputs: pdf
                .map(|bytes| {
                    vec![InputFile {
                        name: "source.pdf".to_owned(),
                        bytes,
                    }]
                })
                .unwrap_or_default(),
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

const SPLIT: [&str; 7] = [
    "split",
    "--pdf",
    "/in/source.pdf",
    "--out",
    "/out",
    "--deadline-secs",
    "100",
];

#[tokio::test]
async fn the_tool_prints_its_usage() {
    let finished = run_tool(None, &["--help"]).await;
    assert_eq!(finished.exit_code, 0);
    assert!(finished.stdout.contains("split"), "{}", finished.stdout);
}

#[tokio::test]
async fn f01_r09_exit_codes_and_one_line_codes() {
    let one_page = pdf::build(&[Page::a4().body(&["x"])], false);
    let cases: [(Vec<u8>, &[&str], i32, &str); 4] = [
        (b"%PDF-1.4\nnot really".to_vec(), &[], 10, "FILE_CORRUPT"),
        (pdf::build(&[Page::a4()], true), &[], 10, "FILE_CORRUPT"),
        (pdf::plain(5), &["--max-pages", "3"], 11, "INPUT_TOO_LARGE"),
        (
            one_page,
            &["--max-page-points", "100"],
            11,
            "INPUT_TOO_LARGE",
        ),
    ];
    for (bytes, extra, exit_code, code) in cases {
        let mut args = SPLIT.to_vec();
        args.extend_from_slice(extra);
        let finished = run_tool(Some(bytes), &args).await;
        assert_eq!(finished.exit_code, exit_code, "{code}");
        assert_eq!(finished.stdout.trim(), code);
        assert!(!finished.work.out_dir().join("result.json").exists());
    }
}

#[tokio::test]
async fn f01_r09_the_tools_own_deadline_ends_with_its_code() {
    let mut args = SPLIT[..6].to_vec();
    args.push("1");
    let finished = run_tool(Some(pdf::plain(60)), &args).await;
    assert_eq!(finished.exit_code, 12);
    assert_eq!(finished.stdout.trim(), "FILE_TIMEOUT");
}

#[tokio::test]
async fn f01_r16_the_rotation_of_a_page_is_reported() {
    let pages = [Page::a4().body(&["a"]), Page::a4().rotated(90).body(&["b"])];
    let finished = run_tool(Some(pdf::build(&pages, false)), &SPLIT).await;
    assert_eq!(finished.exit_code, 0, "{}", finished.stdout);
    let result = std::fs::read_to_string(finished.work.out_dir().join("result.json")).unwrap();
    let value: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert_eq!(value["pages"][0]["rotation"], 0);
    assert_eq!(value["pages"][1]["rotation"], 90);
}

/// By hand only. `SANDBOX_TRY_PDF=<file>` is put at `/in/source.pdf`; `SANDBOX_TRY_COMMAND` is run
/// with `sh -c` in the sandbox (default: the split tool). Prints the exit code, the standard
/// output and the list of files written. Run with:
/// `SANDBOX_TRY_SAMPLE=qr` uses a built-in page with a QR code instead of a file.
/// `SANDBOX_TRY_PDF=file.pdf cargo test -p ai-media --test t1_35_tool manual -- --ignored --nocapture`
#[tokio::test]
#[ignore = "by hand"]
async fn manual_run_in_the_sandbox() {
    let command = std::env::var("SANDBOX_TRY_COMMAND").unwrap_or_else(|_| {
        "python3 /opt/file-tool/file_tool.py split --pdf /in/source.pdf --out /out --deadline-secs 100"
            .to_owned()
    });
    let finished = run_tool_command(&command).await;
    println!("exit {}\n{}", finished.exit_code, finished.stdout);
    if let Ok(entries) = std::fs::read_dir(finished.work.out_dir()) {
        for entry in entries.flatten() {
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            println!("file {:?} {size}", entry.file_name());
        }
    }
    if let Ok(result) = std::fs::read_to_string(finished.work.out_dir().join("result.json")) {
        println!("{result}");
    }
}

async fn run_tool_command(command: &str) -> SandboxOutput {
    docker_sandbox()
        .run(SandboxJob {
            label: Uuid::now_v7().to_string(),
            command: vec!["sh".to_owned(), "-c".to_owned(), command.to_owned()],
            inputs: pdf_input(),
            limits: SandboxLimits {
                memory_mb: 1024,
                cpus: 2.0,
                pids: 128,
                max_output_bytes: 1 << 30,
                max_file_bytes: 1 << 27,
                deadline: Duration::from_secs(600),
            },
            monitor: Arc::new(NoMonitor),
        })
        .await
        .unwrap()
}

fn pdf_input() -> Vec<InputFile> {
    let sample = (std::env::var("SANDBOX_TRY_SAMPLE").as_deref() == Ok("qr")).then(|| {
        let (page, _) = Page::a4()
            .body(&["Scan the code."])
            .number_at_bottom("12")
            .qr("https://example.invalid/audio", 200.0, 400.0, 4.0);
        pdf::build(&[page], false)
    });
    std::env::var("SANDBOX_TRY_PDF")
        .ok()
        .and_then(|path| std::fs::read(path).ok())
        .or(sample)
        .map(|bytes| {
            vec![InputFile {
                name: "source.pdf".to_owned(),
                bytes,
            }]
        })
        .unwrap_or_default()
}
