//! The Claude adapter: one HTTPS call to `/v1/messages`. The request never carries `tools` or
//! `tool_choice`; the answer is read as text. The key is sent in one header and printed nowhere.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use serde_json::{Map, Value, json};

use super::AdapterError;
use super::llm::{LlmClient, LlmPart, LlmReply, LlmRequest};
use crate::domain::codes::{JobCode, ProviderError};
use crate::secret::Secret;

pub const PROVIDER: &str = "claude";
pub const ACCOUNT: &str = "env";
pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
const API_VERSION: &str = "2023-06-01";
const MAX_REPLY_BYTES: usize = 4 * 1_048_576;
/// A `Retry-After` longer than this is ignored in favour of the normal retry delays.
const MAX_RETRY_AFTER_SECS: u64 = 60;
/// The only sampling settings a profile may pass on.
const ALLOWED_PARAMS: [&str; 3] = ["temperature", "top_p", "stop_sequences"];

#[derive(Debug, Clone)]
pub struct ClaudeSettings {
    pub api_key: Secret,
    pub base_url: String,
    pub timeout: Duration,
}

/// The host of `http(s)://host[:port]/...`, without brackets.
fn host_of(url: &str) -> Option<&str> {
    let authority = url.split_once("://")?.1.split(['/', '?', '#']).next()?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, rest)| rest);
    if let Some(inner) = host_port.strip_prefix('[') {
        return inner.split(']').next();
    }
    host_port.split(':').next()
}

/// The base URL is the provider's own address, or a loopback address (tests, local stubs).
pub fn check_base_url(url: &str) -> Result<String, AdapterError> {
    let trimmed = url.trim_end_matches('/');
    if trimmed == DEFAULT_BASE_URL {
        return Ok(trimmed.to_owned());
    }
    let scheme_ok = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    let loopback = host_of(trimmed).is_some_and(|host| {
        host == "localhost"
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    });
    if scheme_ok && loopback && !trimmed.contains('@') {
        Ok(trimmed.to_owned())
    } else {
        Err(AdapterError::HostNotAllowed)
    }
}

pub struct ClaudeClient {
    http: reqwest::Client,
    url: String,
    key: Secret,
}

impl ClaudeClient {
    pub fn new(settings: &ClaudeSettings) -> Result<Self, AdapterError> {
        let base = check_base_url(&settings.base_url)?;
        let http = reqwest::Client::builder()
            .timeout(settings.timeout)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|_| AdapterError::HttpClient)?;
        Ok(Self {
            http,
            url: format!("{base}/v1/messages"),
            key: settings.api_key.clone(),
        })
    }
}

fn body_of(request: &LlmRequest) -> Value {
    let content: Vec<Value> = request
        .parts
        .iter()
        .map(|part| match part {
            LlmPart::Text(text) => json!({"type": "text", "text": text}),
            LlmPart::Image { media_type, bytes } => json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": media_type,
                    "data": STANDARD.encode(bytes),
                },
            }),
        })
        .collect();
    let mut body = Map::new();
    body.insert("model".to_owned(), json!(request.model));
    body.insert("max_tokens".to_owned(), json!(request.max_tokens));
    body.insert("system".to_owned(), json!(request.system));
    body.insert(
        "messages".to_owned(),
        json!([{"role": "user", "content": content}]),
    );
    if let Value::Object(params) = &request.params {
        for key in ALLOWED_PARAMS {
            if let Some(value) = params.get(key) {
                body.insert(key.to_owned(), value.clone());
            }
        }
    }
    Value::Object(body)
}

/// Text and token counts of a good answer; anything else is a bad reply.
fn reply_of(bytes: &[u8]) -> Result<LlmReply, ProviderError> {
    let bad = || ProviderError::retryable(JobCode::ProviderBadReply);
    let value: Value = serde_json::from_slice(bytes).map_err(|_| bad())?;
    let content = value
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    let text: String = content
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect();
    let usage = value.get("usage").ok_or_else(bad)?;
    let count = |name: &str| usage.get(name).and_then(Value::as_u64).ok_or_else(bad);
    Ok(LlmReply {
        text,
        input_tokens: count("input_tokens")?,
        output_tokens: count("output_tokens")?,
        stop_reason: value
            .get("stop_reason")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

fn error_of(status: StatusCode, retry_after: Option<u64>) -> ProviderError {
    match status.as_u16() {
        429 => {
            let error = ProviderError::retryable(JobCode::ProviderRateLimited);
            match retry_after {
                Some(seconds) if seconds <= MAX_RETRY_AFTER_SECS => {
                    error.after(Duration::from_secs(seconds))
                }
                _ => error,
            }
        }
        401 | 403 => ProviderError::permanent(JobCode::ProviderRejected),
        500..=599 => ProviderError::retryable(JobCode::ProviderUnavailable),
        _ => ProviderError::permanent(JobCode::InputInvalid),
    }
}

impl ClaudeClient {
    async fn call(&self, request: &LlmRequest) -> Result<LlmReply, ProviderError> {
        request.check()?;
        let sent = self
            .http
            .post(&self.url)
            .header("x-api-key", self.key.expose())
            .header("anthropic-version", API_VERSION)
            .header("content-type", "application/json")
            .json(&body_of(request))
            .send()
            .await;
        let mut response = match sent {
            Ok(response) => response,
            Err(error) if error.is_timeout() => {
                return Err(ProviderError::retryable(JobCode::ProviderTimeout));
            }
            Err(_) => return Err(ProviderError::retryable(JobCode::ProviderUnavailable)),
        };
        let status = response.status();
        if !status.is_success() {
            let request_id = response
                .headers()
                .get("request-id")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let retry_after = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|text| text.trim().parse::<u64>().ok());
            tracing::warn!(
                status = status.as_u16(),
                request_id = request_id.as_deref().unwrap_or(""),
                "the model provider answered an error"
            );
            return Err(error_of(status, retry_after));
        }
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    bytes.extend_from_slice(&chunk);
                    if bytes.len() > MAX_REPLY_BYTES {
                        return Err(ProviderError::retryable(JobCode::ProviderBadReply));
                    }
                }
                Ok(None) => break,
                Err(error) if error.is_timeout() => {
                    return Err(ProviderError::retryable(JobCode::ProviderTimeout));
                }
                Err(_) => return Err(ProviderError::retryable(JobCode::ProviderUnavailable)),
            }
        }
        reply_of(&bytes)
    }
}

impl LlmClient for ClaudeClient {
    fn provider(&self) -> &'static str {
        PROVIDER
    }

    fn account(&self) -> &'static str {
        ACCOUNT
    }

    fn complete<'a>(
        &'a self,
        request: &'a LlmRequest,
    ) -> BoxFuture<'a, Result<LlmReply, ProviderError>> {
        Box::pin(self.call(request))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f14_r02_claude_adapter_refuses_non_declared_hosts() {
        for ok in [
            "https://api.anthropic.com",
            "https://api.anthropic.com/",
            "http://127.0.0.1:9000",
            "http://localhost:9000/",
            "http://[::1]:9000",
        ] {
            assert!(check_base_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "https://example.com",
            "https://api.anthropic.com.evil.example",
            "http://127.0.0.1@evil.example",
            "http://127.0.0.1.evil.example",
            "http://localhost.evil.example",
            "ftp://127.0.0.1",
            "127.0.0.1",
            "https://api.anthropic.com/v1",
        ] {
            assert!(check_base_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_body_has_no_tools_and_only_allowed_params() {
        let mut request = LlmRequest::new(
            "m",
            "sys",
            vec![
                LlmPart::Text("hi".to_owned()),
                LlmPart::Image {
                    media_type: "image/png".to_owned(),
                    bytes: vec![1, 2, 3],
                },
            ],
            100,
        );
        request.params = json!({"temperature": 0.2, "tools": [{"name": "x"}], "top_k": 5});
        let body = body_of(&request);
        let keys: Vec<&str> = body
            .as_object()
            .map(|map| map.keys().map(String::as_str).collect())
            .unwrap_or_default();
        assert!(!keys.contains(&"tools") && !keys.contains(&"tool_choice"));
        assert!(keys.contains(&"temperature") && !keys.contains(&"top_k"));
        assert_eq!(body["messages"][0]["content"][1]["source"]["data"], "AQID");
    }

    #[test]
    fn statuses_map_to_codes_and_retry_flags() {
        let code = |status: u16, after: Option<u64>| {
            let error = error_of(StatusCode::from_u16(status).unwrap(), after);
            (error.code, error.retryable, error.retry_after)
        };
        assert_eq!(
            code(429, Some(7)),
            (
                JobCode::ProviderRateLimited,
                true,
                Some(Duration::from_secs(7))
            )
        );
        assert_eq!(
            code(429, Some(3600)),
            (JobCode::ProviderRateLimited, true, None)
        );
        assert_eq!(code(401, None), (JobCode::ProviderRejected, false, None));
        assert_eq!(code(403, None), (JobCode::ProviderRejected, false, None));
        assert_eq!(code(400, None), (JobCode::InputInvalid, false, None));
        assert_eq!(code(500, None), (JobCode::ProviderUnavailable, true, None));
        assert_eq!(code(529, None), (JobCode::ProviderUnavailable, true, None));
    }
}
