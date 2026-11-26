//! The edits a person can make to a section draft (F01-R03).

use uuid::Uuid;

pub const MAX_OPS_PER_REQUEST: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Op {
    /// Unique per version: an op seen before is skipped, so a retry cannot apply twice.
    pub id: Uuid,
    pub kind: OpKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpKind {
    SetAnswer {
        question: i32,
        accepted: Vec<String>,
    },
    ClearFlag {
        question: i32,
        flag: String,
    },
    /// Keeps `[start_ms, end_ms)` of the source timeline of the part.
    SetAudioCut {
        part: i32,
        start_ms: i32,
        end_ms: i32,
    },
    /// Puts `duration_ms` of silence at the source position `at_ms`.
    InsertSilence {
        part: i32,
        at_ms: i32,
        duration_ms: i32,
    },
    /// Hides a suggestion of the preview for a part.
    DismissHint {
        part: i32,
        code: String,
    },
}
