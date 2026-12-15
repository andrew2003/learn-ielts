//! Text to speech behind one trait, plus a fake and a scripted engine for tests. No real provider
//! is built yet: the owner chooses one after listening, and it will be one more file here.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

use futures_util::future::BoxFuture;

use super::fake::FAKE_PROVIDER;
use crate::domain::codes::{JobCode, ProviderError};

pub const MAX_AUDIO_BYTES: usize = 5 * 1_048_576;
pub const MAX_AUDIO_MS: u64 = 120_000;
pub const CONTENT_TYPES: [&str; 2] = ["audio/wav", "audio/mpeg"];
const SAMPLE_RATE: u64 = 16_000;
const WAV_HEADER_BYTES: usize = 44;
const FAKE_MIN_MS: u64 = 400;
const FAKE_MS_PER_CHAR: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechRequest {
    pub text: String,
    pub voice_id: String,
    pub model: String,
}

/// What an engine returns. [`Speech::check`] says whether it may be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Speech {
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub duration_ms: u64,
}

impl Speech {
    /// Bytes 1 to 5 MiB, a known content type, a length of 1 ms to two minutes.
    pub fn check(&self) -> Result<(), ProviderError> {
        let size_ok = (1..=MAX_AUDIO_BYTES).contains(&self.bytes.len());
        let type_ok = CONTENT_TYPES.contains(&self.content_type.as_str());
        let time_ok = (1..=MAX_AUDIO_MS).contains(&self.duration_ms);
        if size_ok && type_ok && time_ok {
            Ok(())
        } else {
            Err(ProviderError::permanent(JobCode::ProviderBadReply))
        }
    }
}

pub trait TtsEngine: Send + Sync {
    /// The engine that really spoke (`fake` for a fake).
    fn provider(&self) -> &'static str;
    fn synthesize<'a>(
        &'a self,
        request: &'a SpeechRequest,
    ) -> BoxFuture<'a, Result<Speech, ProviderError>>;
}

/// The one function callers use: any engine in, checked audio out.
pub async fn speak(
    engine: &dyn TtsEngine,
    request: &SpeechRequest,
) -> Result<Speech, ProviderError> {
    let speech = engine.synthesize(request).await?;
    speech.check()?;
    Ok(speech)
}

/// A WAV file of 16-bit mono 16 kHz silence: the 44-byte header and zeros.
pub fn silent_wav(duration_ms: u64) -> Vec<u8> {
    let samples = SAMPLE_RATE * duration_ms / 1000;
    let data_bytes = u32::try_from(samples * 2).unwrap_or(u32::MAX);
    let rate = u32::try_from(SAMPLE_RATE).unwrap_or(16_000);
    let mut bytes = Vec::with_capacity(WAV_HEADER_BYTES + data_bytes as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    bytes.resize(WAV_HEADER_BYTES + data_bytes as usize, 0);
    bytes
}

/// The length of a WAV file made by [`silent_wav`] (16-bit mono), from its header. `None` when
/// the header and the size do not agree.
pub fn wav_duration_ms(bytes: &[u8]) -> Option<u64> {
    let header = bytes.get(..WAV_HEADER_BYTES)?;
    let word = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(header.get(at..at + 4)?.try_into().ok()?))
    };
    let data = word(40)?;
    let rate = word(24)?;
    let consistent = header.get(..4) == Some(b"RIFF")
        && header.get(8..12) == Some(b"WAVE")
        && header.get(36..40) == Some(b"data")
        && word(4)? == data.checked_add(36)?
        && usize::try_from(data).ok()? == bytes.len() - WAV_HEADER_BYTES
        && rate > 0;
    consistent.then(|| u64::from(data) / 2 * 1000 / u64::from(rate))
}

fn fake_speech(request: &SpeechRequest) -> Speech {
    let chars = u64::try_from(request.text.chars().count()).unwrap_or(0);
    let duration_ms = (chars * FAKE_MS_PER_CHAR).max(FAKE_MIN_MS);
    Speech {
        bytes: silent_wav(duration_ms),
        content_type: "audio/wav".to_owned(),
        duration_ms,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Silence of a length that follows the text. Deterministic. Calls no network.
#[derive(Debug, Default)]
pub struct FakeTts;

impl TtsEngine for FakeTts {
    fn provider(&self) -> &'static str {
        FAKE_PROVIDER
    }

    fn synthesize<'a>(
        &'a self,
        request: &'a SpeechRequest,
    ) -> BoxFuture<'a, Result<Speech, ProviderError>> {
        Box::pin(async move { Ok(fake_speech(request)) })
    }
}

/// For tests: voices that fail, a list of answers played in order, and a record of the voices
/// asked for. When the list is empty the answer is the one [`FakeTts`] gives.
#[derive(Default)]
pub struct ScriptedTts {
    script: Mutex<VecDeque<Result<Speech, ProviderError>>>,
    failing: Mutex<BTreeMap<String, ProviderError>>,
    calls: Mutex<Vec<String>>,
}

impl ScriptedTts {
    pub fn new(script: Vec<Result<Speech, ProviderError>>) -> Self {
        Self {
            script: Mutex::new(script.into()),
            ..Self::default()
        }
    }

    /// Makes every request for `voice_id` fail with `error`.
    #[must_use]
    pub fn failing(self, voice_id: &str, error: ProviderError) -> Self {
        lock(&self.failing).insert(voice_id.to_owned(), error);
        self
    }

    /// The voice of each request, in order.
    pub fn calls(&self) -> Vec<String> {
        lock(&self.calls).clone()
    }

    pub fn call_count(&self) -> usize {
        lock(&self.calls).len()
    }
}

impl TtsEngine for ScriptedTts {
    fn provider(&self) -> &'static str {
        FAKE_PROVIDER
    }

    fn synthesize<'a>(
        &'a self,
        request: &'a SpeechRequest,
    ) -> BoxFuture<'a, Result<Speech, ProviderError>> {
        Box::pin(async move {
            lock(&self.calls).push(request.voice_id.clone());
            if let Some(error) = lock(&self.failing).get(&request.voice_id) {
                return Err(*error);
            }
            let next = lock(&self.script).pop_front();
            next.unwrap_or_else(|| Ok(fake_speech(request)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f03_r04_fake_wav_is_valid_and_has_the_reported_length() {
        let request = SpeechRequest {
            text: "Please write your name.".to_owned(),
            voice_id: "fake-us-1".to_owned(),
            model: "fake-tts".to_owned(),
        };
        let speech = fake_speech(&request);
        assert_eq!(speech.content_type, "audio/wav");
        assert_eq!(speech.duration_ms, 23 * 60);
        assert_eq!(wav_duration_ms(&speech.bytes), Some(speech.duration_ms));
        assert!(speech.check().is_ok());
        let short = SpeechRequest {
            text: "Hi".to_owned(),
            ..request
        };
        assert_eq!(fake_speech(&short).duration_ms, 400);
        assert_eq!(wav_duration_ms(b"RIFF"), None);
    }

    #[test]
    fn f03_r04_speech_that_cannot_be_stored_is_a_bad_reply() {
        let good = fake_speech(&SpeechRequest {
            text: "Hello".to_owned(),
            voice_id: "v".to_owned(),
            model: "m".to_owned(),
        });
        let bad = [
            Speech {
                bytes: Vec::new(),
                ..good.clone()
            },
            Speech {
                bytes: vec![0; MAX_AUDIO_BYTES + 1],
                ..good.clone()
            },
            Speech {
                content_type: "audio/ogg".to_owned(),
                ..good.clone()
            },
            Speech {
                duration_ms: 0,
                ..good.clone()
            },
            Speech {
                duration_ms: MAX_AUDIO_MS + 1,
                ..good
            },
        ];
        for speech in bad {
            let error = speech.check().unwrap_err();
            assert_eq!(
                (error.code, error.retryable),
                (JobCode::ProviderBadReply, false)
            );
        }
    }
}
