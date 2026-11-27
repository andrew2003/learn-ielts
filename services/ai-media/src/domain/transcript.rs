//! What a speech engine returns: words with a start, an end and a confidence. Times are
//! integer milliseconds on the timeline of the source audio.

use serde::{Deserialize, Serialize};

use super::codes::{JobCode, JobError};

pub const MAX_WORDS: usize = 200_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub language: String,
    pub duration_ms: u64,
    pub words: Vec<Word>,
    pub provider: String,
    pub model: String,
}

impl Transcript {
    /// Refuses output no consumer could use. The same audio gives the same output, so the
    /// failure is not worth a retry. A word that ends after the audio is cut to the end of the audio.
    pub fn validate(&mut self) -> Result<(), JobError> {
        let bad = || JobError::permanent(JobCode::SttFailed);
        if self.words.len() > MAX_WORDS {
            return Err(bad());
        }
        let mut previous_start = 0;
        for word in &mut self.words {
            if word.text.trim().is_empty()
                || word.start_ms > word.end_ms
                || word.start_ms < previous_start
                || !(0.0..=1.0).contains(&word.confidence)
            {
                return Err(bad());
            }
            previous_start = word.start_ms;
            word.end_ms = word.end_ms.min(self.duration_ms).max(word.start_ms);
        }
        Ok(())
    }
}
