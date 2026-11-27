//! Local Whisper, run as a child process. The child gets a clean environment (no keys, no
//! model download), the audio path as one argument, and a time limit.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use super::AdapterError;
use super::stt::{SttEngine, SttOptions};
use crate::domain::codes::{JobCode, ProviderError};
use crate::domain::transcript::{Transcript, Word};

pub const PROVIDER: &str = "whisper_local";
const MAX_STDOUT_BYTES: u64 = 32 * 1_048_576;
/// The only variables the child gets from this process.
const PASSED_VARIABLES: [&str; 3] = ["PATH", "HOME", "LANG"];

#[derive(Debug, Clone)]
pub struct WhisperSettings {
    /// A program and fixed arguments, split on white space. Quotes are not understood.
    pub command: String,
    pub models_dir: PathBuf,
    pub timeout: Duration,
}

pub struct WhisperLocal {
    program: String,
    fixed_args: Vec<String>,
    models_dir: PathBuf,
    timeout: Duration,
}

#[derive(Deserialize)]
struct RawWord {
    text: String,
    start_s: f64,
    end_s: f64,
    probability: f64,
}

#[derive(Deserialize)]
struct RawTranscript {
    language: String,
    duration_s: f64,
    words: Vec<RawWord>,
}

/// Seconds as whole milliseconds, rounded; `None` for a time no audio can have.
fn millis(seconds: f64) -> Option<u64> {
    if seconds.is_finite() && (0.0..=1.0e9).contains(&seconds) {
        Some((seconds * 1000.0).round() as u64)
    } else {
        None
    }
}

fn transcript_of(raw: RawTranscript, options: &SttOptions) -> Result<Transcript, ProviderError> {
    let bad = || ProviderError::permanent(JobCode::SttFailed);
    let mut words = Vec::with_capacity(raw.words.len());
    for word in raw.words {
        words.push(Word {
            text: word.text,
            start_ms: millis(word.start_s).ok_or_else(bad)?,
            end_ms: millis(word.end_s).ok_or_else(bad)?,
            confidence: word.probability as f32,
        });
    }
    Ok(Transcript {
        language: raw.language,
        duration_ms: millis(raw.duration_s).ok_or_else(bad)?,
        words,
        provider: PROVIDER.to_owned(),
        model: options.model.clone(),
    })
}

/// What the child gets of this process's environment: a few harmless variables, and the switch
/// that stops it downloading a model. No key and no setting of the service reaches it.
pub fn child_environment(
    parent: &dyn Fn(&str) -> Option<OsString>,
) -> Vec<(&'static str, OsString)> {
    let mut variables: Vec<(&'static str, OsString)> = PASSED_VARIABLES
        .iter()
        .filter_map(|name| parent(name).map(|value| (*name, value)))
        .collect();
    variables.push(("HF_HUB_OFFLINE", OsString::from("1")));
    variables
}

impl WhisperLocal {
    pub fn new(settings: &WhisperSettings) -> Result<Self, AdapterError> {
        let mut parts = settings.command.split_whitespace().map(str::to_owned);
        let program = parts.next().ok_or(AdapterError::NoSttCommand)?;
        Ok(Self {
            program,
            fixed_args: parts.collect(),
            models_dir: settings.models_dir.clone(),
            timeout: settings.timeout,
        })
    }

    async fn run(&self, audio: &Path, options: &SttOptions) -> Result<Transcript, ProviderError> {
        let is_file = tokio::fs::metadata(audio)
            .await
            .is_ok_and(|meta| meta.is_file());
        if !is_file {
            return Err(ProviderError::permanent(JobCode::AudioNotFound));
        }
        let mut command = Command::new(&self.program);
        command
            .args(&self.fixed_args)
            .arg("--audio")
            .arg(audio)
            .arg("--model")
            .arg(&options.model)
            .arg("--models-dir")
            .arg(&self.models_dir)
            .arg("--language")
            .arg(&options.language)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for (name, value) in child_environment(&|name| std::env::var_os(name)) {
            command.env(name, value);
        }
        let mut child = command
            .spawn()
            .map_err(|_| ProviderError::retryable(JobCode::SttFailed))?;
        let Some(stdout) = child.stdout.take() else {
            return Err(ProviderError::retryable(JobCode::SttFailed));
        };
        let work = async {
            let mut bytes = Vec::new();
            let mut limited = stdout.take(MAX_STDOUT_BYTES + 1);
            limited
                .read_to_end(&mut bytes)
                .await
                .map_err(|_| ProviderError::retryable(JobCode::SttFailed))?;
            if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_STDOUT_BYTES {
                return Err(ProviderError::permanent(JobCode::SttFailed));
            }
            let status = child
                .wait()
                .await
                .map_err(|_| ProviderError::retryable(JobCode::SttFailed))?;
            if !status.success() {
                return Err(ProviderError::retryable(JobCode::SttFailed));
            }
            Ok(bytes)
        };
        let outcome = tokio::time::timeout(self.timeout, work).await;
        let bytes = match outcome {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(error)) => {
                let _ = child.kill().await;
                return Err(error);
            }
            Err(_elapsed) => {
                let _ = child.kill().await;
                return Err(ProviderError::retryable(JobCode::SttTimeout));
            }
        };
        let raw: RawTranscript = serde_json::from_slice(&bytes)
            .map_err(|_| ProviderError::permanent(JobCode::SttFailed))?;
        transcript_of(raw, options)
    }
}

impl SttEngine for WhisperLocal {
    fn provider(&self) -> &'static str {
        PROVIDER
    }

    fn transcribe<'a>(
        &'a self,
        audio: &'a Path,
        options: &'a SttOptions,
    ) -> BoxFuture<'a, Result<Transcript, ProviderError>> {
        Box::pin(self.run(audio, options))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_child_environment_has_no_key_and_works_offline() {
        let parent = |name: &str| match name {
            "PATH" => Some(OsString::from("/usr/bin")),
            "HOME" => Some(OsString::from("/home/x")),
            "ANTHROPIC_API_KEY" => Some(OsString::from("a-key")),
            "DATABASE_URL" => Some(OsString::from("postgres://x")),
            _ => None,
        };
        let names: Vec<&str> = child_environment(&parent)
            .iter()
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(names, ["PATH", "HOME", "HF_HUB_OFFLINE"]);
    }

    #[test]
    fn seconds_become_whole_milliseconds() {
        assert_eq!(millis(0.52), Some(520));
        assert_eq!(millis(0.9249), Some(925));
        assert_eq!(millis(-0.1), None);
        assert_eq!(millis(f64::NAN), None);
        assert_eq!(millis(1.0e12), None);
    }
}
