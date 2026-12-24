//! The steps a new profile version goes through before new jobs use it, and who gets it on the
//! way: draft, capability, calibration, shadow, canary, active.

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::kinds::{Capability, kind_info};
use super::profile::{
    ANSWER_SUGGEST_TASK, CLASSIFY_TASK, GRAMMAR_EXERCISES_TASK, Profile, TRAP_MARK_TASK,
};

pub const DEFAULT_PERCENT: u32 = 10;
pub const MAX_PERCENT: u32 = 50;
pub const DEFAULT_SHADOW_LIMIT: u32 = 20;
pub const MAX_SHADOW_LIMIT: u32 = 100;

/// Tasks whose second run would do something besides answering: they write to the shared pool
/// or ask `content` for the answers again.
const NO_SHADOW: [&str; 4] = [
    GRAMMAR_EXERCISES_TASK,
    CLASSIFY_TASK,
    TRAP_MARK_TASK,
    ANSWER_SUGGEST_TASK,
];

pub const REASON_NOT_GRADING: &str = "NOT_GRADING";
pub const REASON_NOT_SUPPORTED: &str = "NOT_SUPPORTED";
pub const REASON_NO_SAMPLE: &str = "NO_SAMPLE";

/// Where a version is. `Retired` is never stored: it is a version that was active once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Draft,
    Capability,
    Calibration,
    Shadow,
    Canary,
    Active,
    Retired,
    Discarded,
}

impl Stage {
    const ALL: [Self; 8] = [
        Self::Draft,
        Self::Capability,
        Self::Calibration,
        Self::Shadow,
        Self::Canary,
        Self::Active,
        Self::Retired,
        Self::Discarded,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Capability => "capability",
            Self::Calibration => "calibration",
            Self::Shadow => "shadow",
            Self::Canary => "canary",
            Self::Active => "active",
            Self::Retired => "retired",
            Self::Discarded => "discarded",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|stage| stage.as_str() == text)
    }

    /// The step after this one; `None` at the end.
    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Draft => Some(Self::Capability),
            Self::Capability => Some(Self::Calibration),
            Self::Calibration => Some(Self::Shadow),
            Self::Shadow => Some(Self::Canary),
            Self::Canary => Some(Self::Active),
            Self::Active | Self::Retired | Self::Discarded => None,
        }
    }

    /// Between the draft and active: only one version of a task may be here.
    pub const fn is_candidate(self) -> bool {
        matches!(
            self,
            Self::Capability | Self::Calibration | Self::Shadow | Self::Canary
        )
    }
}

/// Why a change to a profile was refused. The code is what the caller shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    StageChanged,
    CandidateInProgress,
    CapabilityMissing,
    CalibrationRequired,
    ShadowFailed,
    CanaryFailed,
    ConfirmationMismatch,
    VersionWasActive,
    NothingToGoBack,
    NeverActive,
    GradingHasNoFallback,
    SameAsActive,
    NoProfile,
}

impl Refusal {
    pub const fn code(self) -> &'static str {
        match self {
            Self::StageChanged => "STAGE_CHANGED",
            Self::CandidateInProgress => "CANDIDATE_IN_PROGRESS",
            Self::CapabilityMissing => "CAPABILITY_MISSING",
            Self::CalibrationRequired => "CALIBRATION_REQUIRED",
            Self::ShadowFailed => "SHADOW_FAILED",
            Self::CanaryFailed => "CANARY_FAILED",
            Self::ConfirmationMismatch => "CONFIRMATION_MISMATCH",
            Self::VersionWasActive => "VERSION_WAS_ACTIVE",
            Self::NothingToGoBack => "NOTHING_TO_GO_BACK",
            Self::NeverActive => "NEVER_ACTIVE",
            Self::GradingHasNoFallback => "GRADING_HAS_NO_FALLBACK",
            Self::SameAsActive => "SAME_AS_ACTIVE",
            Self::NoProfile => "NO_PROFILE",
        }
    }
}

/// Grading tasks give a band, so they change only after calibration and never fall back.
pub fn is_grading(task: &str) -> bool {
    task.starts_with("grade.") || task == "pronunciation.score"
}

pub fn shadow_supported(task: &str) -> bool {
    kind_info(task).is_some_and(|info| info.capability == Capability::Llm)
        && !NO_SHADOW.contains(&task)
}

/// Why the calibration step is passed over, or why a task cannot get past it. No calibration run
/// exists yet, so a grading task stops here.
pub fn calibration_step(task: &str) -> Result<&'static str, Refusal> {
    if is_grading(task) {
        Err(Refusal::CalibrationRequired)
    } else {
        Ok(REASON_NOT_GRADING)
    }
}

/// The finished jobs a version has had so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Finished {
    pub total: i64,
    pub failed: i64,
}

impl Finished {
    pub const fn all_failed(self) -> bool {
        self.total > 0 && self.failed == self.total
    }
}

/// Whether this user is on the candidate. The same user is always on the same side.
pub fn in_canary(task: &str, user: Uuid, percent: u32) -> bool {
    let digest = Sha256::new()
        .chain_update(task.as_bytes())
        .chain_update(user.as_bytes())
        .finalize();
    let mut first = [0_u8; 8];
    first.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(first) % 100 < u64::from(percent)
}

/// One field that differs between two versions, as text.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FieldChange {
    pub field: &'static str,
    pub from: String,
    pub to: String,
}

/// What would change by going from `from` to `to`.
pub fn changes(from: &Profile, to: &Profile) -> Vec<FieldChange> {
    let fields = |profile: &Profile| {
        [
            ("provider", profile.provider.clone()),
            ("model", profile.model.clone()),
            ("prompt_version", profile.prompt_version.to_string()),
            ("mode", profile.mode.clone()),
            (
                "params",
                serde_json::Value::Object(profile.params.clone()).to_string(),
            ),
        ]
    };
    fields(from)
        .into_iter()
        .zip(fields(to))
        .filter(|((_, from), (_, to))| from != to)
        .map(|((field, from), (_, to))| FieldChange { field, from, to })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f14_r03_the_steps_are_one_chain_from_draft_to_active() {
        let mut stage = Stage::Draft;
        let mut path = vec![stage];
        while let Some(next) = stage.next() {
            stage = next;
            path.push(stage);
        }
        assert_eq!(
            path.iter().map(|stage| stage.as_str()).collect::<Vec<_>>(),
            [
                "draft",
                "capability",
                "calibration",
                "shadow",
                "canary",
                "active"
            ]
        );
        for stage in Stage::ALL {
            assert_eq!(Stage::parse(stage.as_str()), Some(stage));
            assert_eq!(
                stage.is_candidate(),
                path[1..5].contains(&stage),
                "{stage:?}"
            );
        }
    }

    #[test]
    fn f14_r03_only_tasks_without_side_effects_run_twice() {
        for task in ["vocab.autofill", "import.ocr", "grammar.feedback"] {
            assert!(shadow_supported(task), "{task}");
        }
        for task in [
            "grammar.exercises",
            "import.classify",
            "import.trap_mark",
            "import.answer_suggest",
            "stt.words",
            "tts.synthesize",
            "grade.writing",
        ] {
            assert!(!shadow_supported(task), "{task}");
        }
    }

    #[test]
    fn f14_r03_all_failed_needs_at_least_one_job() {
        assert!(!Finished::default().all_failed());
        assert!(
            !Finished {
                total: 2,
                failed: 1
            }
            .all_failed()
        );
        assert!(
            Finished {
                total: 2,
                failed: 2
            }
            .all_failed()
        );
    }

    #[test]
    fn f14_r03_a_canary_takes_about_its_share_of_the_users() {
        let inside = (0..1000_u128)
            .filter(|number| in_canary("vocab.autofill", Uuid::from_u128(*number), 10))
            .count();
        assert!((60..=140).contains(&inside), "{inside}");
    }
}
