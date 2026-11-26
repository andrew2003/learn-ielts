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
    /// Needs the audio editor; refused until it exists.
    SetAudioCut,
    /// Needs the audio editor; refused until it exists.
    InsertSilence,
}

impl OpKind {
    pub fn is_available(&self) -> bool {
        matches!(self, Self::SetAnswer { .. } | Self::ClearFlag { .. })
    }
}
