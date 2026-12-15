//! `tts.synthesize`: the speech of a word or a sentence, made once per owner, voice and text. A
//! voice that is unknown or fails is replaced by the default voice once. The text is in the job
//! input only: it is never logged, stored with the audio, or returned.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use uuid::Uuid;

use crate::adapters::AdapterSet;
use crate::adapters::object_store::{KeyRules, ObjectStore};
use crate::adapters::tts::{Speech, SpeechRequest, speak};
use crate::domain::codes::{JobCode, JobError};
use crate::domain::output::{JobMeta, JobOutput};
use crate::domain::tts::{Owner, Unit, normalise, resolve_voice, text_sha256};
use crate::domain::voices::voices_of;
use crate::store::tts::{self as audio_store, NewAudio};
use crate::worker::{JobContext, JobHandler};

pub use crate::domain::tts::{KIND, SCHEMA};

pub struct TtsHandler {
    store: Arc<dyn ObjectStore>,
    adapters: Arc<AdapterSet>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    unit: String,
    text: String,
    voice_id: Option<String>,
    owner: String,
    user_id: Option<Uuid>,
}

fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

fn internal() -> JobError {
    JobError::permanent(JobCode::Internal)
}

fn database(error: &sqlx::Error) -> JobError {
    tracing::error!(error = %error, "database error while making speech");
    JobError::retryable(JobCode::Internal)
}

impl TtsHandler {
    pub fn new(store: Arc<dyn ObjectStore>, adapters: Arc<AdapterSet>) -> Self {
        Self { store, adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input: Input = serde_json::from_value(context.input.clone()).map_err(|_| invalid())?;
        let unit = Unit::parse(&input.unit).ok_or_else(invalid)?;
        let owner = match (input.owner.as_str(), input.user_id, context.user_id) {
            ("user", Some(user), Some(job_user)) if user == job_user => Owner::User(user),
            ("system", None, None) => Owner::System,
            _ => return Err(invalid()),
        };
        let text = normalise(unit, &input.text).map_err(|_| invalid())?;
        let sha = text_sha256(&text);
        let profile = context.profile.clone().ok_or_else(internal)?;
        let (voices, default_voice) = voices_of(&profile.params).ok_or_else(internal)?;
        let known = |id: &str| voices.iter().any(|voice| voice.id == id);
        let requested = input
            .voice_id
            .as_deref()
            .unwrap_or(default_voice.as_str())
            .to_owned();
        let first = resolve_voice(input.voice_id.as_deref(), known, &default_voice).to_owned();
        let pool = context.pool();

        context.set_step("find_audio").await;
        if let Some(row) = audio_store::find(pool, owner, &first, &sha)
            .await
            .map_err(|e| database(&e))?
        {
            return Ok(self.output(
                &row.view(&requested),
                &profile.provider,
                &profile.model,
                context,
                0,
            ));
        }
        let engine = self.adapters.tts_for(&profile)?;

        context.set_step("synthesize").await;
        let mut meta = JobMeta::new(
            engine.provider(),
            &profile.model,
            None,
            engine.provider(),
            context.attempt,
        );
        let make = |voice: &str| SpeechRequest {
            text: text.clone(),
            voice_id: voice.to_owned(),
            model: profile.model.clone(),
        };
        let mut spoken_by = first.clone();
        let mut attempt = speak(engine.as_ref(), &make(&first)).await;
        meta.calls = 1;
        if let Err(error) = attempt
            && !error.retryable
            && first != default_voice
        {
            tracing::warn!(job_id = %context.id, code = %error, "a voice failed; using the default voice");
            if let Some(row) = audio_store::find(pool, owner, &default_voice, &sha)
                .await
                .map_err(|e| database(&e))?
            {
                return Ok(self.output(
                    &row.view(&requested),
                    &profile.provider,
                    &profile.model,
                    context,
                    meta.calls,
                ));
            }
            spoken_by.clone_from(&default_voice);
            attempt = speak(engine.as_ref(), &make(&default_voice)).await;
            meta.calls = 2;
        }
        let speech: Speech = attempt?;

        context.set_step("store").await;
        let key = KeyRules::tts_key(owner.key(), &spoken_by, &sha, &speech.content_type)
            .ok_or_else(internal)?;
        self.store
            .put(&key, speech.bytes.clone(), &speech.content_type)
            .await
            .map_err(|e| e.job_error())?;
        let row = audio_store::insert_or_get(
            pool,
            &NewAudio {
                id: Uuid::now_v7(),
                owner,
                voice_id: &spoken_by,
                text_sha256: &sha,
                unit: unit.as_str(),
                char_count: text.chars().count(),
                object_key: &key,
                content_type: &speech.content_type,
                byte_size: speech.bytes.len(),
                duration_ms: speech.duration_ms,
                provider: engine.provider(),
                model: &profile.model,
                profile_version: profile.version,
                now: time::OffsetDateTime::now_utc(),
            },
        )
        .await
        .map_err(|e| database(&e))?;
        tracing::info!(
            job_id = %context.id,
            voice = %spoken_by,
            chars = text.chars().count(),
            "speech was made"
        );
        Ok(JobOutput {
            schema: SCHEMA.to_owned(),
            meta,
            output: Some(row.view(&requested).to_json()),
            warnings: Vec::new(),
        })
    }

    fn output(
        &self,
        view: &crate::domain::tts::AudioView,
        provider: &str,
        model: &str,
        context: &JobContext,
        calls: u32,
    ) -> JobOutput {
        let mut meta = JobMeta::new(provider, model, None, provider, context.attempt);
        meta.calls = calls;
        JobOutput {
            schema: SCHEMA.to_owned(),
            meta,
            output: Some(view.to_json()),
            warnings: Vec::new(),
        }
    }
}

impl JobHandler for TtsHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
