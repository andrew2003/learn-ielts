//! Speech to words behind one trait, plus a fake and a scripted engine for tests.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;

use futures_util::future::BoxFuture;

use super::fake::FAKE_PROVIDER;
use crate::domain::codes::{JobCode, ProviderError};
use crate::domain::transcript::{Transcript, Word};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttOptions {
    pub language: String,
    pub model: String,
}

pub trait SttEngine: Send + Sync {
    /// The engine that really ran (`fake` for a fake).
    fn provider(&self) -> &'static str;
    fn transcribe<'a>(
        &'a self,
        audio: &'a Path,
        options: &'a SttOptions,
    ) -> BoxFuture<'a, Result<Transcript, ProviderError>>;
}

/// The one function callers use: any engine in, a checked transcript out.
pub async fn words_for(
    engine: &dyn SttEngine,
    audio: &Path,
    options: &SttOptions,
) -> Result<Transcript, ProviderError> {
    let mut transcript = engine.transcribe(audio, options).await?;
    transcript.validate()?;
    Ok(transcript)
}

const SENTENCE: &str = "the quick brown fox jumps over the lazy dog";
const WORD_SPACING_MS: u64 = 300;
const WORD_LENGTH_MS: u64 = 250;

/// Words of a fixed sentence, 300 ms apart. Reads no file.
#[derive(Debug, Default)]
pub struct FakeStt;

impl SttEngine for FakeStt {
    fn provider(&self) -> &'static str {
        FAKE_PROVIDER
    }

    fn transcribe<'a>(
        &'a self,
        _audio: &'a Path,
        options: &'a SttOptions,
    ) -> BoxFuture<'a, Result<Transcript, ProviderError>> {
        Box::pin(async move {
            let words: Vec<Word> = SENTENCE
                .split(' ')
                .zip(0u64..)
                .map(|(text, index)| Word {
                    text: text.to_owned(),
                    start_ms: index * WORD_SPACING_MS,
                    end_ms: index * WORD_SPACING_MS + WORD_LENGTH_MS,
                    confidence: 0.9,
                })
                .collect();
            let duration_ms = u64::try_from(words.len()).unwrap_or(0) * WORD_SPACING_MS;
            Ok(Transcript {
                language: options.language.clone(),
                duration_ms,
                words,
                provider: FAKE_PROVIDER.to_owned(),
                model: options.model.clone(),
            })
        })
    }
}

/// Plays a list of answers in order, for tests.
pub struct ScriptedStt {
    script: Mutex<VecDeque<Result<Transcript, ProviderError>>>,
}

impl ScriptedStt {
    pub fn new(script: Vec<Result<Transcript, ProviderError>>) -> Self {
        Self {
            script: Mutex::new(script.into()),
        }
    }
}

impl SttEngine for ScriptedStt {
    fn provider(&self) -> &'static str {
        FAKE_PROVIDER
    }

    fn transcribe<'a>(
        &'a self,
        _audio: &'a Path,
        _options: &'a SttOptions,
    ) -> BoxFuture<'a, Result<Transcript, ProviderError>> {
        Box::pin(async move {
            let next = self
                .script
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .pop_front();
            next.unwrap_or(Err(ProviderError::permanent(JobCode::Internal)))
        })
    }
}
