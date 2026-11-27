#![cfg(test)]

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ai_media::adapters::claude::{ClaudeClient, ClaudeSettings};
use ai_media::adapters::llm::{LlmClient, LlmPart, LlmRequest, MAX_IMAGE_BYTES};
use ai_media::adapters::whisper_local::WhisperSettings;
use ai_media::adapters::{AdapterError, AdapterSet, LiveSettings, Mode, RealFactory};
use ai_media::config::{Config, ConfigError};
use ai_media::domain::codes::JobCode;
use ai_media::secret::Secret;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const KEY: &str = "test-key-do-not-print-0123456789";
const STUB_TEXT: &str = "STUB-PROVIDER-ERROR-TEXT";

#[derive(Debug, Clone)]
struct Recorded {
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

struct StubReply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: String,
    delay: Duration,
}

impl StubReply {
    fn error(status: u16) -> Self {
        Self {
            status,
            headers: vec![("request-id", "req_123".to_owned())],
            body: json!({"type": "error", "error": {"message": STUB_TEXT}}).to_string(),
            delay: Duration::ZERO,
        }
    }

    fn ok(text: &str) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body: json!({
                "content": [{"type": "text", "text": text}, {"type": "text", "text": "!"}],
                "usage": {"input_tokens": 12, "output_tokens": 34},
                "stop_reason": "end_turn"
            })
            .to_string(),
            delay: Duration::ZERO,
        }
    }
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> io::Result<Recorded> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Err(io::Error::other("closed"));
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let mut lines = head.lines();
    let path = lines
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .unwrap_or_default()
        .to_owned();
    let headers: HashMap<String, String> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let length: usize = headers
        .get("content-length")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    while buffer.len() < head_end + length {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    Ok(Recorded {
        path,
        headers,
        body: buffer[head_end..].to_vec(),
    })
}

async fn start_stub(replies: Vec<StubReply>) -> (String, Arc<Mutex<Vec<Recorded>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen: Arc<Mutex<Vec<Recorded>>> = Arc::default();
    let queue = Arc::new(Mutex::new(std::collections::VecDeque::from(replies)));
    let recorded = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let (recorded, queue) = (recorded.clone(), queue.clone());
            tokio::spawn(async move {
                let Ok(request) = read_request(&mut stream).await else {
                    return;
                };
                recorded.lock().unwrap().push(request);
                let reply = queue.lock().unwrap().pop_front();
                let reply = reply.unwrap_or_else(|| StubReply::error(500));
                tokio::time::sleep(reply.delay).await;
                let mut head = format!(
                    "HTTP/1.1 {} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n",
                    reply.status,
                    reply.body.len()
                );
                for (name, value) in &reply.headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                head.push_str("\r\n");
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(reply.body.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    (url, seen)
}

fn client(url: &str, timeout: Duration) -> ClaudeClient {
    ClaudeClient::new(&ClaudeSettings {
        api_key: Secret::new(KEY.to_owned()),
        base_url: url.to_owned(),
        timeout,
    })
    .unwrap()
}

fn request() -> LlmRequest {
    LlmRequest::new(
        "model-x",
        "be brief",
        vec![
            LlmPart::Text("hello".to_owned()),
            LlmPart::Image {
                media_type: "image/png".to_owned(),
                bytes: vec![1, 2, 3],
            },
        ],
        321,
    )
}

#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl io::Write for Logs {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Logs {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

fn capture(logs: &Logs) -> tracing::subscriber::DefaultGuard {
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_max_level(tracing::Level::TRACE)
        .finish();
    tracing::subscriber::set_default(subscriber)
}

#[tokio::test]
async fn f14_r02_claude_adapter_sends_the_documented_request() {
    let (url, seen) = start_stub(vec![StubReply::ok("{\"a\":1}")]).await;
    let mut asked = request();
    asked.params = json!({"temperature": 0.1, "tools": [{"name": "x"}], "tool_choice": "any"});
    let reply = client(&url, Duration::from_secs(5))
        .complete(&asked)
        .await
        .unwrap();
    assert_eq!(reply.text, "{\"a\":1}!");
    assert_eq!((reply.input_tokens, reply.output_tokens), (12, 34));
    assert_eq!(reply.stop_reason.as_deref(), Some("end_turn"));
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let call = &seen[0];
    assert_eq!(call.path, "/v1/messages");
    assert_eq!(call.headers["x-api-key"], KEY);
    assert_eq!(call.headers["anthropic-version"], "2023-06-01");
    assert_eq!(call.headers["content-type"], "application/json");
    let body: Value = serde_json::from_slice(&call.body).unwrap();
    assert_eq!(body["model"], "model-x");
    assert_eq!(body["max_tokens"], 321);
    assert_eq!(body["system"], "be brief");
    assert_eq!(body["temperature"], 0.1);
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(
        body["messages"][0]["content"][0],
        json!({"type": "text", "text": "hello"})
    );
    assert_eq!(
        body["messages"][0]["content"][1],
        json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AQID"}})
    );
    assert!(body.get("tools").is_none() && body.get("tool_choice").is_none());
}

#[tokio::test]
async fn f14_r02_claude_adapter_maps_http_errors_and_never_leaks_the_key_or_provider_text() {
    let logs = Logs::default();
    let _guard = capture(&logs);
    let mut rate_limited = StubReply::error(429);
    rate_limited.headers.push(("retry-after", "12".to_owned()));
    let mut too_long = StubReply::error(429);
    too_long.headers.push(("retry-after", "900".to_owned()));
    let mut slow = StubReply::ok("{}");
    slow.delay = Duration::from_secs(3);
    let mut garbage = StubReply::ok("");
    garbage.body = format!("<html>{STUB_TEXT}</html>");
    let mut no_usage = StubReply::ok("{}");
    no_usage.body = json!({"content": [{"type": "text", "text": STUB_TEXT}]}).to_string();
    let (url, _) = start_stub(vec![
        rate_limited,
        too_long,
        StubReply::error(401),
        StubReply::error(403),
        StubReply::error(400),
        StubReply::error(500),
        StubReply::error(529),
        slow,
        garbage,
        no_usage,
    ])
    .await;
    let model = client(&url, Duration::from_millis(500));
    let mut outcomes = Vec::new();
    for _ in 0..10 {
        let error = model.complete(&request()).await.unwrap_err();
        outcomes.push((error.code, error.retryable, error.retry_after));
    }
    assert_eq!(
        outcomes,
        [
            (
                JobCode::ProviderRateLimited,
                true,
                Some(Duration::from_secs(12))
            ),
            (JobCode::ProviderRateLimited, true, None),
            (JobCode::ProviderRejected, false, None),
            (JobCode::ProviderRejected, false, None),
            (JobCode::InputInvalid, false, None),
            (JobCode::ProviderUnavailable, true, None),
            (JobCode::ProviderUnavailable, true, None),
            (JobCode::ProviderTimeout, true, None),
            (JobCode::ProviderBadReply, true, None),
            (JobCode::ProviderBadReply, true, None),
        ]
    );
    let unreachable = client("http://127.0.0.1:1", Duration::from_secs(2))
        .complete(&request())
        .await
        .unwrap_err();
    assert_eq!(
        (unreachable.code, unreachable.retryable),
        (JobCode::ProviderUnavailable, true)
    );
    let printed = format!("{outcomes:?} {unreachable:?} {}", logs.text());
    assert!(!printed.contains(KEY) && !printed.contains(STUB_TEXT));
    assert!(logs.text().contains("req_123"));
}

#[tokio::test]
async fn f14_r02_claude_adapter_refuses_non_declared_hosts_and_big_images() {
    let settings = |url: &str| LiveSettings {
        claude: Some(ClaudeSettings {
            api_key: Secret::new(KEY.to_owned()),
            base_url: url.to_owned(),
            timeout: Duration::from_secs(1),
        }),
        whisper: Some(WhisperSettings {
            command: "true".to_owned(),
            models_dir: "/tmp".into(),
            timeout: Duration::from_secs(1),
        }),
    };
    let refused = AdapterSet::build(Mode::Live, &settings("https://example.com"), &RealFactory);
    assert_eq!(refused.err(), Some(AdapterError::HostNotAllowed));
    assert!(AdapterSet::build(Mode::Live, &settings("http://127.0.0.1:9"), &RealFactory).is_ok());
    assert!(
        AdapterSet::build(
            Mode::Live,
            &settings("https://api.anthropic.com"),
            &RealFactory
        )
        .is_ok()
    );
    let from_env = Config::from_lookup(&|name| match name {
        "DATABASE_URL" => Some("postgres://ai_media:x@127.0.0.1/db".to_owned()),
        "AI_MEDIA_MODE" => Some("live".to_owned()),
        "ANTHROPIC_BASE_URL" => Some("https://example.com".to_owned()),
        "ANTHROPIC_API_KEY" => Some(KEY.to_owned()),
        _ => None,
    });
    let error = from_env.err().unwrap();
    assert_eq!(error, ConfigError::HostNotAllowed("ANTHROPIC_BASE_URL"));
    assert!(!error.to_string().contains(KEY));

    let (url, seen) = start_stub(vec![StubReply::ok("{}")]).await;
    let model = client(&url, Duration::from_secs(5));
    let mut big = request();
    big.parts = vec![LlmPart::Image {
        media_type: "image/png".to_owned(),
        bytes: vec![0; MAX_IMAGE_BYTES + 1],
    }];
    let error = model.complete(&big).await.unwrap_err();
    assert_eq!(
        (error.code, error.retryable),
        (JobCode::InputTooLarge, false)
    );
    let mut odd = request();
    odd.parts = vec![LlmPart::Image {
        media_type: "image/gif".to_owned(),
        bytes: vec![0; 3],
    }];
    assert_eq!(
        model.complete(&odd).await.unwrap_err().code,
        JobCode::InputInvalid
    );
    assert!(seen.lock().unwrap().is_empty());
    let mut at_limit = request();
    at_limit.parts = vec![LlmPart::Image {
        media_type: "image/png".to_owned(),
        bytes: vec![0; MAX_IMAGE_BYTES],
    }];
    assert!(model.complete(&at_limit).await.is_ok());
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn f14_r02_api_key_is_not_printed_by_debug_error_or_log() {
    let logs = Logs::default();
    let _guard = capture(&logs);
    let config = Config::from_lookup(&|name| match name {
        "DATABASE_URL" => Some("postgres://ai_media:x@127.0.0.1/db".to_owned()),
        "ANTHROPIC_API_KEY" => Some(KEY.to_owned()),
        _ => None,
    })
    .unwrap();
    let live = config.live_settings();
    let (url, _) = start_stub(vec![StubReply::error(401)]).await;
    let model = client(&url, Duration::from_secs(2));
    let error = model.complete(&request()).await.unwrap_err();
    let printed = format!("{config:?} {live:?} {error:?} {error} {}", logs.text());
    assert!(printed.contains("***"));
    assert!(!printed.contains(KEY));
}
