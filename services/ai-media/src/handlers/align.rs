//! `import.align`: puts a start and an end on each sentence of a part from the words a speech
//! engine heard. It reads the words file of the user's own import and nothing else, calls no
//! model and writes nothing. The book text is never in the output.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::adapters::object_store::{KeyRules, ObjectStore};
use crate::domain::align::align_part;
use crate::domain::codes::{JobCode, JobError};
use crate::domain::output::{JobMeta, JobOutput, Warning};
use crate::domain::tokens::tokenize;
use crate::domain::transcript::Transcript;
use crate::worker::{JobContext, JobHandler};

pub const KIND: &str = "import.align";
pub const SCHEMA: &str = "alignment@1";
pub const MAX_SENTENCES: usize = 600;
pub const MAX_SENTENCE_CHARS: usize = 1500;
pub const MAX_WORDS_FILE: u64 = 8 * 1_048_576;
pub const MAX_BOOK_TOKENS: usize = 12_000;
pub const MAX_STT_TOKENS: usize = 30_000;
pub const LOW_MATCH_CODE: &str = "LOW_MATCH";

pub struct AlignHandler {
    store: Arc<dyn ObjectStore>,
}

#[derive(Deserialize)]
struct SentenceIn {
    seq: u32,
    text: String,
}

#[derive(Deserialize)]
struct Input {
    import_id: Uuid,
    part: u8,
    words_key: String,
    sentences: Vec<SentenceIn>,
}

fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

fn too_large() -> JobError {
    JobError::permanent(JobCode::InputTooLarge)
}

impl AlignHandler {
    pub fn new(store: Arc<dyn ObjectStore>) -> Self {
        Self { store }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input: Input = serde_json::from_value(context.input.clone()).map_err(|_| invalid())?;
        let user = context.user_id.ok_or_else(invalid)?;
        let rules = KeyRules { user };
        if !(1..=4).contains(&input.part)
            || input.sentences.is_empty()
            || input.sentences.len() > MAX_SENTENCES
            || !rules.may_read_import(input.import_id, &input.words_key)
        {
            return Err(invalid());
        }
        let mut last = 0;
        for sentence in &input.sentences {
            if sentence.seq <= last || sentence.text.chars().count() > MAX_SENTENCE_CHARS {
                return Err(invalid());
            }
            last = sentence.seq;
        }

        context.set_step("read_words").await;
        let bytes = self
            .store
            .get(&input.words_key, MAX_WORDS_FILE)
            .await
            .map_err(|e| e.job_error())?;
        let mut words: Transcript = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        words.validate().map_err(|_| invalid())?;
        let book_tokens: usize = input
            .sentences
            .iter()
            .map(|s| tokenize(&s.text).len())
            .sum();
        let stt_tokens: usize = words.words.iter().map(|w| tokenize(&w.text).len()).sum();
        if book_tokens > MAX_BOOK_TOKENS || stt_tokens > MAX_STT_TOKENS {
            return Err(too_large());
        }
        context.report_progress(20).await;

        context.set_step("match").await;
        let texts: Vec<String> = input.sentences.iter().map(|s| s.text.clone()).collect();
        let duration = words.duration_ms;
        let aligned =
            tokio::task::spawn_blocking(move || align_part(&texts, &words.words, duration))
                .await
                .map_err(|_| JobError::permanent(JobCode::Internal))?;
        context.report_progress(90).await;

        let mut warnings = Vec::new();
        let sentences: Vec<_> = input
            .sentences
            .iter()
            .zip(&aligned)
            .enumerate()
            .map(|(index, (sentence, found))| {
                if found.low_match {
                    warnings.push(Warning {
                        path: format!("sentences[{index}]"),
                        code: LOW_MATCH_CODE.to_owned(),
                    });
                }
                json!({
                    "seq": sentence.seq,
                    "start_ms": found.start_ms,
                    "end_ms": found.end_ms,
                    "match_ratio": found.match_ratio,
                    "low_match": found.low_match,
                })
            })
            .collect();
        tracing::info!(job_id = %context.id, sentences = sentences.len(), "the part was aligned");
        Ok(JobOutput {
            schema: SCHEMA.to_owned(),
            meta: JobMeta::new("local", "align", None, "local", context.attempt),
            output: Some(json!({
                "part": input.part,
                "duration_ms": duration,
                "sentences": sentences,
            })),
            warnings,
        })
    }
}

impl JobHandler for AlignHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
