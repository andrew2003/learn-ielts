//! `stt.words`: the audio of one part goes to the speech engine and the words come back with
//! their times. The words go to a file of the import; the job's output holds counts only.

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::adapters::AdapterSet;
use crate::adapters::object_store::{KeyRules, ObjectError, ObjectStore};
use crate::adapters::stt::{SttOptions, words_for};
use crate::domain::codes::{JobCode, JobError};
use crate::domain::output::{JobMeta, JobOutput};
use crate::worker::{JobContext, JobHandler};

pub const KIND: &str = "stt.words";
pub const SCHEMA: &str = "stt_words@1";
pub const MAX_AUDIO_BYTES: u64 = 256 * 1_048_576;
pub const MAX_WORDS_FILE_BYTES: usize = 8 * 1_048_576;
const LANGUAGE: &str = "en";
const LOCAL_ACCOUNT: &str = "local";

pub struct SttWordsHandler {
    store: Arc<dyn ObjectStore>,
    adapters: Arc<AdapterSet>,
    tmp_dir: PathBuf,
}

#[derive(Deserialize)]
struct Input {
    import_id: Uuid,
    part: u8,
    // Read by the key rules; the file id only names the source in the caller's records.
    #[serde(rename = "file_id")]
    _file_id: Uuid,
    source_key: String,
}

fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

fn audio_error(error: ObjectError) -> JobError {
    match error {
        ObjectError::NotFound => JobError::permanent(JobCode::AudioNotFound),
        other => other.job_error(),
    }
}

/// A private copy of the audio on disk. The file is removed when the guard is dropped, on every
/// path out of the job, including a cancel or a panic.
struct TempAudio {
    path: PathBuf,
}

impl Drop for TempAudio {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl SttWordsHandler {
    pub fn new(store: Arc<dyn ObjectStore>, adapters: Arc<AdapterSet>, tmp_dir: PathBuf) -> Self {
        Self {
            store,
            adapters,
            tmp_dir,
        }
    }

    async fn write_private(&self, job: Uuid, bytes: &[u8]) -> Result<TempAudio, JobError> {
        let internal = || JobError::retryable(JobCode::Internal);
        let guard = TempAudio {
            path: self.tmp_dir.join(format!("stt-{job}.audio")),
        };
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        let mut file = options.open(&guard.path).await.map_err(|_| internal())?;
        file.write_all(bytes).await.map_err(|_| internal())?;
        file.flush().await.map_err(|_| internal())?;
        Ok(guard)
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input: Input = serde_json::from_value(context.input.clone()).map_err(|_| invalid())?;
        let user = context.user_id.ok_or_else(invalid)?;
        let rules = KeyRules { user };
        if !(1..=4).contains(&input.part) || !rules.may_read_upload(&input.source_key) {
            return Err(invalid());
        }
        let profile = context
            .profile
            .clone()
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let engine = self.adapters.stt_for(&profile)?;

        context.set_step("read_audio").await;
        let size = self
            .store
            .head(&input.source_key)
            .await
            .map_err(audio_error)?;
        if size > MAX_AUDIO_BYTES {
            return Err(JobError::permanent(JobCode::InputTooLarge));
        }
        let bytes = self
            .store
            .get(&input.source_key, MAX_AUDIO_BYTES)
            .await
            .map_err(audio_error)?;
        let audio = self.write_private(context.id, &bytes).await?;
        drop(bytes);
        context.report_progress(20).await;

        context.set_step("transcribe").await;
        let options = SttOptions {
            language: LANGUAGE.to_owned(),
            model: profile.model.clone(),
        };
        let transcript = words_for(engine.as_ref(), &audio.path, &options).await?;
        drop(audio);
        context.report_progress(85).await;

        context.set_step("store").await;
        let file =
            serde_json::to_vec(&transcript).map_err(|_| JobError::permanent(JobCode::Internal))?;
        if file.len() > MAX_WORDS_FILE_BYTES {
            return Err(JobError::permanent(JobCode::InputTooLarge));
        }
        let words_key = format!(
            "{}stt/part{}.json",
            rules.import_prefix(input.import_id),
            input.part
        );
        self.store
            .put(&words_key, file, "application/json")
            .await
            .map_err(|e| e.job_error())?;
        tracing::info!(job_id = %context.id, part = input.part, words = transcript.words.len(), "the audio was transcribed");
        Ok(JobOutput {
            schema: SCHEMA.to_owned(),
            meta: JobMeta::new(
                engine.provider(),
                &profile.model,
                Some(profile.prompt_version),
                LOCAL_ACCOUNT,
                context.attempt,
            ),
            output: Some(json!({
                "part": input.part,
                "language": transcript.language,
                "duration_ms": transcript.duration_ms,
                "word_count": transcript.words.len(),
                "words_key": words_key,
            })),
            warnings: Vec::new(),
        })
    }
}

impl JobHandler for SttWordsHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
