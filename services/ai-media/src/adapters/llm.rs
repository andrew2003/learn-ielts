//! The language model behind one trait. Nothing above this file knows which provider answers.

use futures_util::future::BoxFuture;
use serde_json::Value;

use crate::domain::codes::{JobCode, ProviderError};

/// An image sent to the model may not be larger than this.
pub const MAX_IMAGE_BYTES: usize = 5 * 1_048_576;
pub const IMAGE_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

#[derive(Debug, Clone, PartialEq)]
pub enum LlmPart {
    Text(String),
    Image { media_type: String, bytes: Vec<u8> },
}

/// A request to a model. There is no field for tools: a model is never given any.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmRequest {
    pub system: String,
    pub parts: Vec<LlmPart>,
    pub max_tokens: u32,
    pub model: String,
    pub params: Value,
    /// The smallest value of the expected shape. Only the fake provider reads it.
    pub expected_example: Option<Value>,
}

impl LlmRequest {
    pub fn new(model: &str, system: &str, parts: Vec<LlmPart>, max_tokens: u32) -> Self {
        Self {
            system: system.to_owned(),
            parts,
            max_tokens,
            model: model.to_owned(),
            params: Value::Object(serde_json::Map::new()),
            expected_example: None,
        }
    }

    /// Refuses what no provider should get: a too large or unknown image.
    pub fn check(&self) -> Result<(), ProviderError> {
        for part in &self.parts {
            if let LlmPart::Image { media_type, bytes } = part {
                if bytes.len() > MAX_IMAGE_BYTES {
                    return Err(ProviderError::permanent(JobCode::InputTooLarge));
                }
                if !IMAGE_TYPES.contains(&media_type.as_str()) {
                    return Err(ProviderError::permanent(JobCode::InputInvalid));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmReply {
    pub text: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub stop_reason: Option<String>,
}

pub trait LlmClient: Send + Sync {
    /// The provider that really answers (`fake` for a fake).
    fn provider(&self) -> &'static str;
    /// Which account pays: `env` for the key of the environment, `fake` for a fake.
    fn account(&self) -> &'static str;
    fn complete<'a>(
        &'a self,
        request: &'a LlmRequest,
    ) -> BoxFuture<'a, Result<LlmReply, ProviderError>>;
}
