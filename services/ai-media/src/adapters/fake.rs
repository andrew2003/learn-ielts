//! Models that never touch the network or the disk.

use std::collections::VecDeque;
use std::sync::Mutex;

use futures_util::future::BoxFuture;

use super::llm::{LlmClient, LlmPart, LlmReply, LlmRequest};
use crate::domain::codes::{JobCode, ProviderError};

pub const FAKE_PROVIDER: &str = "fake";
pub const FAKE_ACCOUNT: &str = "fake";

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn input_size(request: &LlmRequest) -> u64 {
    let parts: usize = request
        .parts
        .iter()
        .map(|part| match part {
            LlmPart::Text(text) => text.len(),
            LlmPart::Image { bytes, .. } => bytes.len(),
        })
        .sum();
    u64::try_from(parts.saturating_add(request.system.len()) / 4 + 1).unwrap_or(1)
}

/// Answers with the smallest value that fits the expected shape. Deterministic.
#[derive(Default)]
pub struct FakeLlm {
    seen: Mutex<Vec<LlmRequest>>,
}

impl FakeLlm {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn requests(&self) -> Vec<LlmRequest> {
        lock(&self.seen).clone()
    }
}

impl LlmClient for FakeLlm {
    fn provider(&self) -> &'static str {
        FAKE_PROVIDER
    }

    fn account(&self) -> &'static str {
        FAKE_ACCOUNT
    }

    fn complete<'a>(
        &'a self,
        request: &'a LlmRequest,
    ) -> BoxFuture<'a, Result<LlmReply, ProviderError>> {
        Box::pin(async move {
            request.check()?;
            lock(&self.seen).push(request.clone());
            let example = request
                .expected_example
                .clone()
                .unwrap_or_else(|| serde_json::json!({}));
            Ok(LlmReply {
                text: example.to_string(),
                input_tokens: input_size(request),
                output_tokens: 8,
                stop_reason: Some("end_turn".to_owned()),
            })
        })
    }
}

/// Plays a list of answers in order, for tests. The list running out is an internal error.
pub struct ScriptedLlm {
    script: Mutex<VecDeque<Result<String, ProviderError>>>,
    seen: Mutex<Vec<LlmRequest>>,
}

impl ScriptedLlm {
    pub fn new(script: Vec<Result<String, ProviderError>>) -> Self {
        Self {
            script: Mutex::new(script.into()),
            seen: Mutex::new(Vec::new()),
        }
    }

    pub fn requests(&self) -> Vec<LlmRequest> {
        lock(&self.seen).clone()
    }

    pub fn calls(&self) -> usize {
        lock(&self.seen).len()
    }
}

impl LlmClient for ScriptedLlm {
    fn provider(&self) -> &'static str {
        FAKE_PROVIDER
    }

    fn account(&self) -> &'static str {
        FAKE_ACCOUNT
    }

    fn complete<'a>(
        &'a self,
        request: &'a LlmRequest,
    ) -> BoxFuture<'a, Result<LlmReply, ProviderError>> {
        Box::pin(async move {
            lock(&self.seen).push(request.clone());
            let next = lock(&self.script).pop_front();
            match next {
                Some(Ok(text)) => Ok(LlmReply {
                    text,
                    input_tokens: 10,
                    output_tokens: 5,
                    stop_reason: Some("end_turn".to_owned()),
                }),
                Some(Err(error)) => Err(error),
                None => Err(ProviderError::permanent(JobCode::Internal)),
            }
        })
    }
}
