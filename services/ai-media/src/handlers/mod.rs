//! The handlers of the file and book kinds, and the monitor that ties a running sandbox to its
//! job.

use futures_util::future::BoxFuture;

use crate::sandbox::Monitor;
use crate::worker::JobContext;

pub mod align;
pub mod answer_suggest;
pub mod autofill;
pub mod classify;
pub mod collocations;
pub mod compose;
pub mod detect_tests;
pub mod grammar_exercises;
pub mod grammar_feedback;
pub mod page_roles;
pub mod page_split;
pub mod recognize;
pub mod sentence_check;
pub mod stt_words;
pub mod transcript;
pub mod translate;
pub mod trap_mark;
pub mod tts;

/// Progress of the tool inside the sandbox fills this part of the job's bar.
const TOOL_FROM: u8 = 20;
const TOOL_SPAN: u8 = 70;

/// Cancel and progress of a sandbox run, on behalf of its job.
pub struct JobMonitor {
    context: JobContext,
}

impl JobMonitor {
    pub fn new(context: JobContext) -> Self {
        Self { context }
    }
}

impl Monitor for JobMonitor {
    fn cancelled(&self) -> BoxFuture<'_, bool> {
        Box::pin(async move { self.context.is_cancelled().await })
    }

    fn progress(&self, percent: u8) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let scaled =
                u16::from(TOOL_FROM) + u16::from(percent.min(100)) * u16::from(TOOL_SPAN) / 100;
            self.context
                .report_progress(u8::try_from(scaled).unwrap_or(TOOL_FROM + TOOL_SPAN))
                .await;
        })
    }
}
