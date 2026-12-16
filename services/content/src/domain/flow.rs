//! The steps of an import, in order, and what to do next. Pure: the store feeds it the facts of
//! one import and carries out what it answers.
//!
//! Every step has an `input_hash` made from what it reads. The same input never runs twice, so
//! a failed step is run again alone, and a changed audio map makes only the steps that read it
//! run again.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use uuid::Uuid;

use super::canon::{hash_json, hex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Step {
    Checked,
    Paged,
    TestsDetected,
    TestsSelected,
    Recognized,
    Transcribed,
    Aligned,
    Preview,
}

/// The steps in the order they run.
pub const ORDER: [Step; 8] = [
    Step::Checked,
    Step::Paged,
    Step::TestsDetected,
    Step::TestsSelected,
    Step::Recognized,
    Step::Transcribed,
    Step::Aligned,
    Step::Preview,
];

/// The scope of every step in this version: one run per import.
pub const WHOLE_IMPORT: &str = "";

impl Step {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Checked => "checked",
            Self::Paged => "paged",
            Self::TestsDetected => "tests_detected",
            Self::TestsSelected => "tests_selected",
            Self::Recognized => "recognized",
            Self::Transcribed => "transcribed",
            Self::Aligned => "aligned",
            Self::Preview => "preview",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        ORDER.into_iter().find(|step| step.as_str() == text)
    }

    /// Steps whose result this one reads or whose change makes this one stale. `checked` is a
    /// gate that only runs first: a new file changes what `paged` or `transcribed` read through
    /// their own hashes, so a new audio file never makes the pages run again, and the other
    /// way round.
    fn depends_on(self) -> &'static [Step] {
        match self {
            Self::Checked => &[],
            Self::Paged | Self::Transcribed => &[],
            Self::TestsDetected => &[Step::Paged],
            Self::TestsSelected => &[Step::TestsDetected],
            Self::Recognized => &[Step::Paged, Step::TestsSelected],
            Self::Aligned => &[Step::Recognized, Step::Transcribed],
            Self::Preview => &[Step::Aligned],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pending,
    Running,
    Done,
    Failed,
    Skipped,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [
            Self::Pending,
            Self::Running,
            Self::Done,
            Self::Failed,
            Self::Skipped,
        ]
        .into_iter()
        .find(|status| status.as_str() == text)
    }

    fn finished(self) -> bool {
        matches!(self, Self::Done | Self::Skipped)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    Test,
    Book,
    SpeakingSet,
}

impl ImportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Book => "book",
            Self::SpeakingSet => "speaking_set",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Test, Self::Book, Self::SpeakingSet]
            .into_iter()
            .find(|kind| kind.as_str() == text)
    }
}

/// How a step starts. A test has one set of files and no choice of tests, so the two steps of a
/// book are skipped.
pub fn initial_status(kind: ImportKind, step: Step) -> Status {
    match (kind, step) {
        (ImportKind::Test, Step::TestsDetected | Step::TestsSelected) => Status::Skipped,
        _ => Status::Pending,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepState {
    pub status: Status,
    pub input_hash: Option<Vec<u8>>,
    pub output_hash: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioMapItem {
    pub file_id: Uuid,
    pub test: i32,
    pub part: i32,
}

/// What a file is, as far as the steps care: which steps read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Pdf,
    Image,
    Word,
    Audio,
}

impl FileKind {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "pdf" => Some(Self::Pdf),
            "image" => Some(Self::Image),
            "word" => Some(Self::Word),
            "audio" => Some(Self::Audio),
            _ => None,
        }
    }

    /// Read by `paged`: a PDF or a photo of pages.
    pub fn is_pages(self) -> bool {
        matches!(self, Self::Pdf | Self::Image)
    }

    /// The family a replacement file must belong to: pages and documents, or audio.
    pub fn is_audio(self) -> bool {
        self == Self::Audio
    }
}

/// One file of an import that is still in it: a rejected file is not a fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFact {
    pub kind: FileKind,
    /// The declared SHA-256.
    pub sha256: String,
}

/// Everything `plan` needs to know about one import.
#[derive(Debug, Clone)]
pub struct Facts {
    pub kind: ImportKind,
    /// The files that are not rejected.
    pub files: Vec<FileFact>,
    pub selected_tests: Vec<i32>,
    pub audio_map: Vec<AudioMapItem>,
    pub steps: BTreeMap<Step, StepState>,
}

fn output_hex(steps: &BTreeMap<Step, StepState>, step: Step) -> Option<String> {
    steps
        .get(&step)
        .and_then(|state| state.output_hash.as_deref())
        .map(hex)
}

fn sorted_map(map: &[AudioMapItem]) -> Vec<Value> {
    let mut sorted: Vec<&AudioMapItem> = map.iter().collect();
    sorted.sort_by_key(|item| (item.test, item.part, item.file_id));
    sorted
        .into_iter()
        .map(|item| json!([item.file_id, item.test, item.part]))
        .collect()
}

/// The sorted hashes of the files `keep` accepts.
fn hashes_of(facts: &Facts, keep: impl Fn(FileKind) -> bool) -> Vec<&str> {
    let mut hashes: Vec<&str> = facts
        .files
        .iter()
        .filter(|file| keep(file.kind))
        .map(|file| file.sha256.as_str())
        .collect();
    hashes.sort_unstable();
    hashes
}

/// What `step` reads, as one hash. `None` for a step the user does (`tests_selected`) and for a
/// step whose inputs are not there yet.
pub fn input_hash(facts: &Facts, step: Step) -> Option<Vec<u8>> {
    let steps = &facts.steps;
    let deps = match step {
        Step::Checked => json!({"files": hashes_of(facts, |_| true)}),
        Step::Paged => json!({"files": hashes_of(facts, FileKind::is_pages)}),
        Step::TestsDetected => json!({"paged": output_hex(steps, Step::Paged)?}),
        Step::TestsSelected => return None,
        Step::Recognized => {
            let mut tests = facts.selected_tests.clone();
            tests.sort_unstable();
            json!({"paged": output_hex(steps, Step::Paged)?, "tests": tests})
        }
        Step::Transcribed => {
            json!({
                "files": hashes_of(facts, FileKind::is_audio),
                "audio_map": sorted_map(&facts.audio_map),
            })
        }
        Step::Aligned => json!({
            "recognized": output_hex(steps, Step::Recognized)?,
            "transcribed": output_hex(steps, Step::Transcribed)?,
        }),
        Step::Preview => json!({"aligned": output_hex(steps, Step::Aligned)?}),
    };
    Some(hash_json(&json!({
        "step": step.as_str(),
        "scope": WHOLE_IMPORT,
        "deps": deps,
    })))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Ask a worker to run the step with this input.
    Run { step: Step, input_hash: Vec<u8> },
    /// The service itself finishes the step.
    FinishLocally { step: Step, input_hash: Vec<u8> },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    /// Finished steps whose input changed: they go back to `pending`, in step order.
    pub resets: Vec<Step>,
    /// The one thing to do next, if anything.
    pub action: Option<Action>,
}

fn reset(state: &mut StepState) {
    state.status = Status::Pending;
    state.input_hash = None;
    state.output_hash = None;
}

/// A step that was asked for and has not answered yet: running, or pending with the input it
/// was asked with.
fn asked(state: &StepState) -> bool {
    state.status == Status::Running
        || (state.status == Status::Pending && state.input_hash.is_some())
}

/// Which steps are stale and what to do next. A done step, or a step that was asked for and has
/// not answered, is stale when its input hash is not the one it ran with, or when a step it
/// depends on is stale. A stale step goes back to `pending` without an input, so the answer of
/// its old run is ignored and it is asked again. The next action is the first `pending` step
/// after steps that are all done or skipped; a failed or running step stops the flow, and
/// `tests_selected` waits for the user.
pub fn plan(facts: &Facts) -> Plan {
    let mut working = facts.clone();
    let mut resets: Vec<Step> = Vec::new();
    for step in ORDER {
        let Some(state) = working.steps.get(&step) else {
            continue;
        };
        if state.status != Status::Done && !asked(state) {
            continue;
        }
        let dependency_reset = step.depends_on().iter().any(|dep| resets.contains(dep));
        let stale = dependency_reset
            || (step != Step::TestsSelected
                && input_hash(&working, step).as_deref() != state.input_hash.as_deref());
        if stale && let Some(state) = working.steps.get_mut(&step) {
            reset(state);
            resets.push(step);
        }
    }
    for step in ORDER {
        let Some(state) = working.steps.get(&step) else {
            continue;
        };
        match state.status {
            Status::Done | Status::Skipped => {}
            Status::Failed | Status::Running => {
                return Plan {
                    resets,
                    action: None,
                };
            }
            Status::Pending => {
                let expected = input_hash(&working, step);
                let action = match (step, expected) {
                    (Step::TestsSelected, _) | (_, None) => None,
                    (_, Some(expected)) if state.input_hash.as_ref() == Some(&expected) => None,
                    (Step::Preview, Some(input_hash)) => {
                        Some(Action::FinishLocally { step, input_hash })
                    }
                    (_, Some(input_hash)) => Some(Action::Run { step, input_hash }),
                };
                return Plan { resets, action };
            }
        }
    }
    Plan {
        resets,
        action: None,
    }
}

/// The state of the import as the contract names it: `failed` when a step failed, else the last
/// step that is done, else `uploaded`.
pub fn state_name(steps: &BTreeMap<Step, StepState>) -> &'static str {
    if steps.values().any(|state| state.status == Status::Failed) {
        return "failed";
    }
    ORDER
        .into_iter()
        .rev()
        .find(|step| steps.get(step).is_some_and(|s| s.status == Status::Done))
        .map_or("uploaded", Step::as_str)
}

/// Percent of the steps that are done or skipped.
pub fn progress_percent(steps: &BTreeMap<Step, StepState>) -> i32 {
    let finished = steps
        .values()
        .filter(|state| state.status.finished())
        .count();
    i32::try_from(finished * 100 / ORDER.len()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(text: &str) -> Vec<u8> {
        hash_json(&json!(text))
    }

    /// An import whose steps have the given statuses; finished steps carry the hash they would
    /// have run with, so only the test's own change makes one stale.
    fn facts(kind: ImportKind, statuses: &[(Step, Status)]) -> Facts {
        let mut facts = Facts {
            kind,
            files: vec![
                FileFact {
                    kind: FileKind::Pdf,
                    sha256: "aa".repeat(32),
                },
                FileFact {
                    kind: FileKind::Audio,
                    sha256: "bb".repeat(32),
                },
            ],
            selected_tests: vec![1],
            audio_map: vec![AudioMapItem {
                file_id: Uuid::from_u128(7),
                test: 1,
                part: 1,
            }],
            steps: BTreeMap::new(),
        };
        for step in ORDER {
            let status = statuses
                .iter()
                .find(|(name, _)| *name == step)
                .map_or_else(|| initial_status(kind, step), |(_, status)| *status);
            facts.steps.insert(
                step,
                StepState {
                    status,
                    input_hash: None,
                    output_hash: None,
                },
            );
        }
        for step in ORDER {
            let done = facts.steps[&step].status == Status::Done;
            if done && let Some(state) = facts.steps.get_mut(&step) {
                state.output_hash = Some(digest(step.as_str()));
            }
        }
        for step in ORDER {
            let status = facts.steps[&step].status;
            if matches!(status, Status::Done | Status::Running | Status::Failed) {
                let hash = input_hash(&facts, step);
                if let Some(state) = facts.steps.get_mut(&step) {
                    state.input_hash = hash;
                }
            }
        }
        facts
    }

    fn all_done(kind: ImportKind) -> Facts {
        let statuses: Vec<(Step, Status)> = ORDER
            .into_iter()
            .map(|step| {
                let status = if initial_status(kind, step) == Status::Skipped {
                    Status::Skipped
                } else {
                    Status::Done
                };
                (step, status)
            })
            .collect();
        facts(kind, &statuses)
    }

    fn run(step: Step, facts: &Facts) -> Option<Action> {
        Some(Action::Run {
            step,
            input_hash: input_hash(facts, step).unwrap_or_default(),
        })
    }

    #[test]
    fn f01_r03_the_first_step_of_a_fresh_import_runs_once() {
        let fresh = facts(ImportKind::Book, &[]);
        assert_eq!(plan(&fresh).action, run(Step::Checked, &fresh));
        let mut asked = fresh.clone();
        asked.steps.get_mut(&Step::Checked).unwrap().input_hash = input_hash(&fresh, Step::Checked);
        assert_eq!(plan(&asked), Plan::default(), "already asked: wait");
    }

    #[test]
    fn f01_r03_flow_table_for_a_book() {
        use Status::{Done, Failed, Pending, Running};
        type Case = (&'static str, Vec<(Step, Status)>, Option<Step>);
        let cases: Vec<Case> = vec![
            (
                "checked done",
                vec![(Step::Checked, Done)],
                Some(Step::Paged),
            ),
            (
                "waits for the user to choose tests",
                vec![
                    (Step::Checked, Done),
                    (Step::Paged, Done),
                    (Step::TestsDetected, Done),
                ],
                None,
            ),
            (
                "recognise after the choice",
                vec![
                    (Step::Checked, Done),
                    (Step::Paged, Done),
                    (Step::TestsDetected, Done),
                    (Step::TestsSelected, Done),
                ],
                Some(Step::Recognized),
            ),
            (
                "a failed step stops the flow",
                vec![
                    (Step::Checked, Done),
                    (Step::Paged, Done),
                    (Step::TestsDetected, Done),
                    (Step::TestsSelected, Done),
                    (Step::Recognized, Done),
                    (Step::Transcribed, Failed),
                ],
                None,
            ),
            (
                "a running step is waited for",
                vec![(Step::Checked, Running)],
                None,
            ),
            (
                "transcribe after recognise",
                vec![
                    (Step::Checked, Done),
                    (Step::Paged, Done),
                    (Step::TestsDetected, Done),
                    (Step::TestsSelected, Done),
                    (Step::Recognized, Done),
                ],
                Some(Step::Transcribed),
            ),
            (
                "align after both",
                vec![
                    (Step::Checked, Done),
                    (Step::Paged, Done),
                    (Step::TestsDetected, Done),
                    (Step::TestsSelected, Done),
                    (Step::Recognized, Done),
                    (Step::Transcribed, Done),
                ],
                Some(Step::Aligned),
            ),
            (
                "nothing before the first step",
                vec![(Step::Checked, Pending)],
                Some(Step::Checked),
            ),
        ];
        for (name, statuses, expected) in cases {
            let facts = facts(ImportKind::Book, &statuses);
            let got = plan(&facts);
            assert!(got.resets.is_empty(), "{name}");
            let step = got.action.as_ref().map(|action| match action {
                Action::Run { step, .. } | Action::FinishLocally { step, .. } => *step,
            });
            assert_eq!(step, expected, "{name}");
        }
    }

    #[test]
    fn a_test_has_no_book_steps_and_the_preview_is_finished_locally() {
        use Status::Done;
        let after_paging = facts(
            ImportKind::Test,
            &[(Step::Checked, Done), (Step::Paged, Done)],
        );
        assert_eq!(
            plan(&after_paging).action,
            run(Step::Recognized, &after_paging)
        );
        let aligned = facts(
            ImportKind::Test,
            &[
                (Step::Checked, Done),
                (Step::Paged, Done),
                (Step::Recognized, Done),
                (Step::Transcribed, Done),
                (Step::Aligned, Done),
            ],
        );
        let got = plan(&aligned);
        assert_eq!(
            got.action,
            Some(Action::FinishLocally {
                step: Step::Preview,
                input_hash: input_hash(&aligned, Step::Preview).unwrap_or_default(),
            })
        );
        assert_eq!(plan(&all_done(ImportKind::Test)), Plan::default());
        assert_eq!(state_name(&all_done(ImportKind::Test).steps), "preview");
    }

    #[test]
    fn f01_r03_changed_audio_map_makes_transcribed_and_aligned_stale_but_not_recognized() {
        let mut changed = all_done(ImportKind::Book);
        changed.audio_map[0].part = 2;
        let got = plan(&changed);
        assert_eq!(
            got.resets,
            [Step::Transcribed, Step::Aligned, Step::Preview]
        );
        let mut after = changed.clone();
        for step in &got.resets {
            if let Some(state) = after.steps.get_mut(step) {
                reset(state);
            }
        }
        assert_eq!(got.action, run(Step::Transcribed, &after));
        assert!(!got.resets.contains(&Step::Recognized));
    }

    #[test]
    fn a_changed_choice_of_tests_makes_recognition_run_again_but_not_transcription() {
        let mut changed = all_done(ImportKind::Book);
        changed.selected_tests = vec![1, 2];
        let got = plan(&changed);
        assert_eq!(got.resets, [Step::Recognized, Step::Aligned, Step::Preview]);
        assert!(matches!(
            got.action,
            Some(Action::Run {
                step: Step::Recognized,
                ..
            })
        ));
    }

    fn file(kind: FileKind, seed: &str) -> FileFact {
        FileFact {
            kind,
            sha256: seed.repeat(32),
        }
    }

    #[test]
    fn f01_r09_a_new_pdf_runs_the_pages_again_and_never_the_speech_to_text() {
        let mut changed = all_done(ImportKind::Book);
        changed.files.push(file(FileKind::Pdf, "cc"));
        let got = plan(&changed);
        assert_eq!(
            got.resets,
            [
                Step::Checked,
                Step::Paged,
                Step::TestsDetected,
                Step::TestsSelected,
                Step::Recognized,
                Step::Aligned,
                Step::Preview
            ]
        );
        assert!(!got.resets.contains(&Step::Transcribed));
        assert!(matches!(
            got.action,
            Some(Action::Run {
                step: Step::Checked,
                ..
            })
        ));
    }

    #[test]
    fn f01_r09_a_new_audio_file_runs_the_speech_to_text_again_and_never_the_pages() {
        let mut changed = all_done(ImportKind::Test);
        changed.files[1] = file(FileKind::Audio, "dd");
        let got = plan(&changed);
        assert_eq!(
            got.resets,
            [
                Step::Checked,
                Step::Transcribed,
                Step::Aligned,
                Step::Preview
            ]
        );
        for kept in [Step::Paged, Step::Recognized] {
            assert!(!got.resets.contains(&kept), "{kept:?}");
        }
    }

    #[test]
    fn f01_r09_a_rejected_file_is_left_out_of_every_hash() {
        let base = all_done(ImportKind::Test);
        let mut with_extra = base.clone();
        with_extra.files.push(file(FileKind::Word, "ee"));
        let mut without = base.clone();
        without.files.pop();
        for step in [Step::Paged, Step::Transcribed] {
            assert_eq!(
                input_hash(&base, step),
                input_hash(&with_extra, step),
                "a Word file is read by no job: {step:?}"
            );
        }
        assert_ne!(
            input_hash(&base, Step::Checked),
            input_hash(&with_extra, Step::Checked)
        );
        assert_ne!(
            input_hash(&base, Step::Transcribed),
            input_hash(&without, Step::Transcribed),
            "the audio file left, the hash changes"
        );
        assert_eq!(
            input_hash(&base, Step::Paged),
            input_hash(&without, Step::Paged)
        );
    }

    #[test]
    fn input_hashes_follow_what_each_step_reads() {
        let base = all_done(ImportKind::Book);
        let hash = |facts: &Facts, step| input_hash(facts, step);
        let mut audio = base.clone();
        audio.audio_map.clear();
        assert_ne!(
            hash(&base, Step::Transcribed),
            hash(&audio, Step::Transcribed)
        );
        for step in [Step::Checked, Step::Paged, Step::Recognized] {
            assert_eq!(hash(&base, step), hash(&audio, step), "{step:?}");
        }
        let mut order = base.clone();
        order.selected_tests = vec![3, 1];
        let mut sorted = base.clone();
        sorted.selected_tests = vec![1, 3];
        assert_eq!(
            hash(&order, Step::Recognized),
            hash(&sorted, Step::Recognized)
        );
        assert_eq!(hash(&base, Step::TestsSelected), None);
        let mut missing = base;
        missing.steps.get_mut(&Step::Paged).unwrap().output_hash = None;
        assert_eq!(hash(&missing, Step::TestsDetected), None);
    }

    #[test]
    fn state_and_progress_follow_the_steps() {
        use Status::{Done, Failed};
        let fresh = facts(ImportKind::Book, &[]);
        assert_eq!(state_name(&fresh.steps), "uploaded");
        assert_eq!(progress_percent(&fresh.steps), 0);
        let some = facts(
            ImportKind::Book,
            &[(Step::Checked, Done), (Step::Paged, Done)],
        );
        assert_eq!(state_name(&some.steps), "paged");
        assert_eq!(progress_percent(&some.steps), 25);
        let failed = facts(
            ImportKind::Book,
            &[(Step::Checked, Done), (Step::Paged, Failed)],
        );
        assert_eq!(state_name(&failed.steps), "failed");
        assert_eq!(progress_percent(&all_done(ImportKind::Book).steps), 100);
        assert_eq!(progress_percent(&facts(ImportKind::Test, &[]).steps), 25);
    }

    #[test]
    fn names_round_trip() {
        for step in ORDER {
            assert_eq!(Step::parse(step.as_str()), Some(step));
        }
        assert_eq!(Step::parse("completed"), None);
        for status in [
            Status::Pending,
            Status::Running,
            Status::Done,
            Status::Failed,
            Status::Skipped,
        ] {
            assert_eq!(Status::parse(status.as_str()), Some(status));
        }
        for kind in [ImportKind::Test, ImportKind::Book, ImportKind::SpeakingSet] {
            assert_eq!(ImportKind::parse(kind.as_str()), Some(kind));
        }
    }

    /// Every combination of the statuses of the eight steps, for a book and for a test.
    fn every_combination(kind: ImportKind) -> Vec<Facts> {
        let choices = [
            Status::Pending,
            Status::Running,
            Status::Done,
            Status::Failed,
        ];
        let free: Vec<Step> = ORDER
            .into_iter()
            .filter(|step| initial_status(kind, *step) != Status::Skipped)
            .collect();
        let total = choices.len().pow(u32::try_from(free.len()).unwrap_or(0));
        (0..total)
            .map(|mut code| {
                let mut statuses = Vec::new();
                for step in &free {
                    statuses.push((*step, choices[code % choices.len()]));
                    code /= choices.len();
                }
                facts(kind, &statuses)
            })
            .collect()
    }

    #[test]
    fn f01_r03_flow_plan_never_runs_a_step_before_its_predecessors() {
        for kind in [ImportKind::Book, ImportKind::Test] {
            for facts in every_combination(kind) {
                let got = plan(&facts);
                let Some(Action::Run { step, .. } | Action::FinishLocally { step, .. }) =
                    got.action.clone()
                else {
                    continue;
                };
                let position = ORDER.iter().position(|s| *s == step).unwrap_or(0);
                for earlier in &ORDER[..position] {
                    let status = facts.steps[earlier].status;
                    assert!(
                        status.finished() && !got.resets.contains(earlier),
                        "{step:?} planned while {earlier:?} is {status:?}"
                    );
                }
                let own = facts.steps[&step].status;
                assert!(
                    own == Status::Pending || got.resets.contains(&step),
                    "{step:?} planned while it is {own:?}"
                );
            }
        }
    }

    #[test]
    fn f01_r03_a_done_step_with_an_unchanged_hash_is_never_planned_or_reset() {
        for kind in [ImportKind::Book, ImportKind::Test] {
            for facts in every_combination(kind) {
                let got = plan(&facts);
                for step in ORDER {
                    let state = &facts.steps[&step];
                    if state.status != Status::Done {
                        continue;
                    }
                    let planned = matches!(
                        &got.action,
                        Some(Action::Run { step: s, .. } | Action::FinishLocally { step: s, .. })
                            if *s == step
                    );
                    assert!(!planned, "{step:?} is done and was planned");
                    let dependency_reset =
                        step.depends_on().iter().any(|dep| got.resets.contains(dep));
                    assert!(
                        !got.resets.contains(&step) || dependency_reset,
                        "{step:?} was reset without a reason"
                    );
                }
            }
        }
    }

    #[test]
    fn f01_r03_a_running_step_whose_input_changed_is_asked_again() {
        use Status::{Done, Running};
        let before_recognized = [
            (Step::Checked, Done),
            (Step::Paged, Done),
            (Step::TestsDetected, Done),
            (Step::TestsSelected, Done),
        ];
        let mut transcribing = facts(
            ImportKind::Book,
            &[
                before_recognized.as_slice(),
                &[(Step::Recognized, Done), (Step::Transcribed, Running)],
            ]
            .concat(),
        );
        assert_eq!(plan(&transcribing), Plan::default(), "unchanged: wait");
        transcribing.audio_map[0].part = 2;
        let got = plan(&transcribing);
        assert_eq!(got.resets, [Step::Transcribed]);
        assert_eq!(got.action, run(Step::Transcribed, &transcribing));

        let mut recognizing = facts(
            ImportKind::Book,
            &[before_recognized.as_slice(), &[(Step::Recognized, Running)]].concat(),
        );
        recognizing.selected_tests = vec![1, 2];
        let got = plan(&recognizing);
        assert_eq!(got.resets, [Step::Recognized]);
        assert_eq!(got.action, run(Step::Recognized, &recognizing));
    }

    #[test]
    fn a_step_asked_before_its_dependency_changed_loses_its_input() {
        use Status::{Done, Pending};
        let mut aligning = facts(
            ImportKind::Book,
            &[
                (Step::Checked, Done),
                (Step::Paged, Done),
                (Step::TestsDetected, Done),
                (Step::TestsSelected, Done),
                (Step::Recognized, Done),
                (Step::Transcribed, Done),
            ],
        );
        let asked_with = input_hash(&aligning, Step::Aligned);
        assert!(matches!(aligning.steps[&Step::Aligned].status, Pending));
        aligning.steps.get_mut(&Step::Aligned).unwrap().input_hash = asked_with;
        assert_eq!(plan(&aligning), Plan::default(), "already asked: wait");
        aligning.selected_tests = vec![2];
        let got = plan(&aligning);
        assert_eq!(got.resets, [Step::Recognized, Step::Aligned]);
        assert!(matches!(
            got.action,
            Some(Action::Run {
                step: Step::Recognized,
                ..
            })
        ));
    }

    /// The combinations of `every_combination` with each mix of changed inputs.
    fn every_changed_combination(kind: ImportKind) -> impl Iterator<Item = Facts> {
        every_combination(kind).into_iter().flat_map(|base| {
            (0u32..8).map(move |mask| {
                let mut facts = base.clone();
                if mask & 1 != 0 {
                    facts.files.push(file(FileKind::Pdf, "cc"));
                }
                if mask & 2 != 0 {
                    facts.selected_tests = vec![1, 2];
                }
                if mask & 4 != 0 {
                    facts.audio_map[0].part = 2;
                }
                facts
            })
        })
    }

    #[test]
    fn f01_r03_no_step_is_left_waiting_for_an_input_that_changed() {
        for kind in [ImportKind::Book, ImportKind::Test] {
            for facts in every_changed_combination(kind) {
                let got = plan(&facts);
                let mut after = facts.clone();
                for step in &got.resets {
                    if let Some(state) = after.steps.get_mut(step) {
                        reset(state);
                    }
                }
                if let Some(
                    Action::Run { step, input_hash } | Action::FinishLocally { step, input_hash },
                ) = &got.action
                    && let Some(state) = after.steps.get_mut(step)
                {
                    state.input_hash = Some(input_hash.clone());
                }
                for step in ORDER {
                    let state = &after.steps[&step];
                    if asked(state) {
                        assert_eq!(
                            state.input_hash,
                            input_hash(&after, step),
                            "{step:?} waits for a stale input"
                        );
                    }
                }
                let before = ORDER
                    .iter()
                    .position(|step| facts.steps[step].status == Status::Failed);
                let Some(Action::Run { step, .. } | Action::FinishLocally { step, .. }) =
                    got.action
                else {
                    continue;
                };
                let position = ORDER.iter().position(|s| *s == step).unwrap_or(0);
                assert!(
                    before.is_none_or(|failed| failed > position),
                    "{step:?} planned after a failed step"
                );
                for earlier in &ORDER[..position] {
                    assert!(
                        after.steps[earlier].status.finished(),
                        "{step:?} planned before {earlier:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn f01_r03_stale_combinations_reset_exactly_the_dependants() {
        for mask in 0u32..16 {
            let mut base = all_done(ImportKind::Book);
            if mask & 1 != 0 {
                base.files.push(file(FileKind::Pdf, "cc"));
            }
            if mask & 2 != 0 {
                base.selected_tests = vec![1, 2];
            }
            if mask & 4 != 0 {
                base.audio_map.clear();
            }
            let got = plan(&base);
            let reset = |step| got.resets.contains(&step);
            assert_eq!(reset(Step::Checked), mask & 1 != 0, "{mask}");
            assert_eq!(reset(Step::Paged), mask & 1 != 0, "{mask}");
            assert_eq!(reset(Step::Recognized), mask & 3 != 0, "{mask}");
            assert_eq!(reset(Step::Transcribed), mask & 4 != 0, "{mask}");
            assert_eq!(reset(Step::Aligned), mask & 7 != 0, "{mask}");
            assert_eq!(reset(Step::Preview), mask & 7 != 0, "{mask}");
        }
    }
}
