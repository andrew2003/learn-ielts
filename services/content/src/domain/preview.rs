//! The preview of a section draft as the owner sees it, and the warnings that come with it.

use serde::Serialize;
use uuid::Uuid;

use super::answers::{Source, effective};
use super::hints::{NO_READING_TIME, reading_time_hints};
use super::library::bears_answers;
use super::playback::{PlaybackPlan, plan};
use super::tree::{
    Answer, AnswerGroup, AnswerOrder, Embed, Question, SectionContent, Skill, WordLimit,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarningKind {
    Flag,
    MissingQuestion,
    NoAnswer,
    /// A suggestion that never stops the person from finishing.
    Hint,
    /// A file that was bad twice and was left out of the import.
    FileRejected,
}

/// Something the owner should look at before the draft is finished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Warning {
    #[serde(skip)]
    pub kind: WarningKind,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<i32>,
    /// The page of the import a hint is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<i32>,
    /// An edit that answers the warning, ready to be sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<Suggestion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub op: &'static str,
    pub at_ms: i32,
    pub duration_ms: i32,
}

/// The code of the warning for a file that was left out.
pub const FILE_REJECTED: &str = "FILE_REJECTED";
/// A part has questions and a video but no transcript yet.
pub const TRANSCRIPT_NEEDED: &str = "TRANSCRIPT_NEEDED";

impl Warning {
    /// A hint that never stops the person from finishing.
    pub fn hint(code: &str, page: Option<i32>) -> Self {
        Self {
            kind: WarningKind::Hint,
            code: code.to_owned(),
            question: None,
            page,
            part: None,
            suggestion: None,
        }
    }

    /// A file of the import that was left out after two bad tries.
    pub fn rejected(part: Option<i32>, page: Option<i32>) -> Self {
        Self {
            kind: WarningKind::FileRejected,
            code: FILE_REJECTED.to_owned(),
            question: None,
            page,
            part,
            suggestion: None,
        }
    }

    /// Finishing needs `confirm_warnings` while one of these is present.
    pub fn blocks_completion(&self) -> bool {
        !matches!(self.kind, WarningKind::Hint)
    }
}

/// One warning per flag, per missing question number and per question without an answer, in
/// question order and then the missing numbers.
pub fn warnings(skill: Skill, content: &SectionContent) -> Vec<Warning> {
    let mut questions: Vec<&Question> = content
        .groups
        .iter()
        .flat_map(|group| group.questions.iter())
        .collect();
    questions.sort_by_key(|question| question.number);
    let mut list = Vec::new();
    for question in questions {
        for flag in &question.flags {
            list.push(Warning {
                kind: WarningKind::Flag,
                code: flag.clone(),
                question: Some(question.number),
                page: None,
                part: None,
                suggestion: None,
            });
        }
        if bears_answers(skill) && question.answers.is_empty() {
            list.push(Warning {
                kind: WarningKind::NoAnswer,
                code: "NO_ANSWER".to_owned(),
                question: Some(question.number),
                page: None,
                part: None,
                suggestion: None,
            });
        }
    }
    for number in content.missing_numbers(skill) {
        list.push(Warning {
            kind: WarningKind::MissingQuestion,
            code: "MISSING_QUESTION".to_owned(),
            question: Some(number),
            page: None,
            part: None,
            suggestion: None,
        });
    }
    list
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preview {
    pub skill: Skill,
    pub revision: i32,
    pub parts: Vec<PartView>,
    pub questions: Vec<QuestionView>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartView {
    pub part: i32,
    pub playback: PlaybackPlan,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embed: Option<Embed>,
    pub groups: Vec<GroupView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GroupView {
    pub id: Uuid,
    pub kind: String,
    pub first_question: i32,
    pub last_question: i32,
    pub instruction: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QuestionView {
    pub number: i32,
    pub part: i32,
    pub question_type: String,
    pub prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word_limit: Option<WordLimit>,
    pub answers: AnswersView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<EvidenceView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_ref: Option<PageRef>,
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnswersView {
    /// `None` while no source has an answer.
    pub effective: Option<EffectiveView>,
    pub ai: Option<AnswerView>,
    pub user: Option<AnswerView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EffectiveView {
    pub source: Source,
    pub accepted: Vec<String>,
    pub group: Option<AnswerGroupView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnswerView {
    pub accepted: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnswerGroupView {
    pub id: Uuid,
    pub questions: Vec<i32>,
    pub accepted_set: Vec<String>,
    pub order: AnswerOrder,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EvidenceView {
    pub text: String,
    pub start_ms: Option<i32>,
    pub end_ms: Option<i32>,
    pub align_score: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageRef {
    pub page: i32,
    pub bbox: [f64; 4],
}

/// Ids of the stored groups, in the order of `SectionContent::groups` and
/// `SectionContent::answer_groups`.
#[derive(Debug, Clone, Copy)]
pub struct Ids<'a> {
    pub groups: &'a [Uuid],
    pub answer_groups: &'a [Uuid],
}

/// `dismissed_hints`: parts whose reading-time suggestion the owner hid.
pub fn build(
    skill: Skill,
    revision: i32,
    content: &SectionContent,
    ids: Ids<'_>,
    dismissed_hints: &[i32],
) -> Preview {
    let mut parts = Vec::new();
    for part in 1..=4 {
        let has_audio = content.audio.iter().any(|file| file.part == part);
        let groups: Vec<GroupView> = content
            .groups
            .iter()
            .zip(ids.groups)
            .filter(|(group, _)| group.part == part)
            .map(|(group, id)| GroupView {
                id: *id,
                kind: group.kind.clone(),
                first_question: group.first_question,
                last_question: group.last_question,
                instruction: group.instruction.clone(),
            })
            .collect();
        let embed = content.embeds.iter().find(|embed| embed.part == part);
        if has_audio || embed.is_some() || !groups.is_empty() {
            parts.push(PartView {
                part,
                playback: plan(&content.audio, &content.audio_edits, part),
                embed: embed.cloned(),
                groups,
            });
        }
    }
    let mut questions: Vec<QuestionView> = content
        .groups
        .iter()
        .flat_map(|group| group.questions.iter())
        .map(|question| question_view(question, content, ids))
        .collect();
    questions.sort_by_key(|question| question.number);
    Preview {
        skill,
        revision,
        parts,
        questions,
        warnings: all_warnings(skill, content, dismissed_hints),
    }
}

/// Parts that have questions and a video but no audio file and no transcript text.
fn transcript_hints(content: &SectionContent) -> Vec<Warning> {
    content
        .embeds
        .iter()
        .filter(|embed| !content.audio.iter().any(|file| file.part == embed.part))
        .filter(|embed| {
            content
                .groups
                .iter()
                .any(|group| group.part == embed.part && !group.questions.is_empty())
        })
        .filter(|embed| {
            !content
                .transcripts
                .iter()
                .any(|t| t.part == embed.part && !t.sentences.is_empty())
        })
        .map(|embed| Warning {
            part: Some(embed.part),
            ..Warning::hint(TRANSCRIPT_NEEDED, None)
        })
        .collect()
}

/// The warnings that need a confirmation, then the suggestions.
fn all_warnings(skill: Skill, content: &SectionContent, dismissed_hints: &[i32]) -> Vec<Warning> {
    let mut list = warnings(skill, content);
    list.extend(transcript_hints(content));
    list.extend(
        reading_time_hints(skill, content, dismissed_hints)
            .into_iter()
            .map(|hint| Warning {
                kind: WarningKind::Hint,
                code: NO_READING_TIME.to_owned(),
                question: None,
                page: None,
                part: Some(hint.part),
                suggestion: Some(Suggestion {
                    op: "insert_silence",
                    at_ms: hint.at_ms,
                    duration_ms: hint.duration_ms,
                }),
            }),
    );
    list
}

fn question_view(question: &Question, content: &SectionContent, ids: Ids<'_>) -> QuestionView {
    let current = |source: Source| -> Option<&Answer> {
        question
            .answers
            .iter()
            .find(|answer| answer.source == source)
    };
    let accepted = |source: Source| current(source).map(|answer| answer.accepted.as_slice());
    let view = |source: Source| {
        current(source).map(|answer| AnswerView {
            accepted: answer.accepted.clone(),
            note: answer.note.clone(),
        })
    };
    let effective = effective(
        accepted(Source::User),
        accepted(Source::Original),
        accepted(Source::Ai),
    )
    .map(|(source, accepted)| EffectiveView {
        source,
        accepted: accepted.to_vec(),
        group: current(source)
            .and_then(|answer| answer.answer_group)
            .and_then(|index| {
                group_view(content.answer_groups.get(index)?, ids.answer_groups, index)
            }),
    });
    let page_ref = question
        .evidence
        .as_ref()
        .and_then(|evidence| Some((evidence.page_number?, evidence.bbox?)))
        .map(|(page, bbox)| PageRef { page, bbox });
    QuestionView {
        number: question.number,
        part: question.part,
        question_type: question.question_type.clone(),
        prompt: question.prompt.clone(),
        word_limit: question.word_limit,
        answers: AnswersView {
            effective,
            ai: view(Source::Ai),
            user: view(Source::User),
        },
        evidence: question.evidence.as_ref().map(|evidence| EvidenceView {
            text: evidence.text.clone(),
            start_ms: evidence.start_ms,
            end_ms: evidence.end_ms,
            align_score: evidence.align_score,
        }),
        page_ref,
        flags: question.flags.clone(),
    }
}

fn group_view(group: &AnswerGroup, ids: &[Uuid], index: usize) -> Option<AnswerGroupView> {
    Some(AnswerGroupView {
        id: *ids.get(index)?,
        questions: group.questions.clone(),
        accepted_set: group.accepted_set.clone(),
        order: group.order,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain::tree::{AudioFile, Evidence, Group};

    fn answer(source: Source, accepted: &[&str]) -> Answer {
        Answer {
            source,
            accepted: accepted.iter().map(|text| (*text).to_owned()).collect(),
            note: None,
            created_by: None,
            answer_group: None,
        }
    }

    fn question(number: i32, answers: Vec<Answer>, flags: &[&str]) -> Question {
        Question {
            lineage_id: Uuid::nil(),
            number,
            part: 1,
            question_type: "form_completion".to_owned(),
            prompt: format!("Q{number}"),
            body: json!({}),
            word_limit: None,
            flags: flags.iter().map(|flag| (*flag).to_owned()).collect(),
            answers,
            evidence: None,
        }
    }

    fn content(questions: Vec<Question>) -> SectionContent {
        let first = questions.first().map_or(1, |q| q.number);
        let last = questions.last().map_or(1, |q| q.number);
        SectionContent {
            audio: vec![AudioFile {
                part: 1,
                position: 1,
                file_id: Uuid::nil(),
                duration_ms: Some(1_000),
            }],
            groups: vec![Group {
                part: 1,
                position: 1,
                kind: "form_completion".to_owned(),
                instruction: "Write ONE WORD.".to_owned(),
                shared_text: None,
                options: None,
                first_question: first,
                last_question: last,
                questions,
            }],
            ..SectionContent::default()
        }
    }

    #[test]
    fn f01_r03_warnings_list_flags_unanswered_questions_and_missing_numbers() {
        let mut questions: Vec<Question> = (1..=40)
            .filter(|n| *n != 37)
            .map(|n| question(n, vec![answer(Source::Original, &["x"])], &[]))
            .collect();
        questions[1].flags = vec!["NEEDS_CHECK_OCR".to_owned(), "AI_ANSWER".to_owned()];
        questions[4].answers.clear();
        let list = warnings(Skill::Listening, &content(questions));
        let got: Vec<(&str, Option<i32>)> = list
            .iter()
            .map(|warning| (warning.code.as_str(), warning.question))
            .collect();
        assert_eq!(
            got,
            [
                ("NEEDS_CHECK_OCR", Some(2)),
                ("AI_ANSWER", Some(2)),
                ("NO_ANSWER", Some(5)),
                ("MISSING_QUESTION", Some(37)),
            ]
        );
        assert!(list.iter().all(Warning::blocks_completion));
    }

    #[test]
    fn f01_r03_a_hint_never_blocks_completion() {
        let hint = Warning {
            kind: WarningKind::Hint,
            code: "READING_TIME".to_owned(),
            question: None,
            page: None,
            part: Some(2),
            suggestion: None,
        };
        assert!(!hint.blocks_completion());
        assert_eq!(
            serde_json::to_value(&hint).unwrap(),
            json!({"code": "READING_TIME", "part": 2})
        );
    }

    #[test]
    fn writing_questions_need_no_answer_and_have_no_missing_numbers() {
        let writing = content(vec![question(1, Vec::new(), &[])]);
        assert!(warnings(Skill::Writing, &writing).is_empty());
    }

    #[test]
    fn f01_r08_the_user_answer_is_effective_and_the_others_stay_visible() {
        let mut with_group = answer(Source::Original, &["a", "b"]);
        with_group.answer_group = Some(0);
        let list = vec![
            question(
                1,
                vec![
                    answer(Source::Original, &["orig"]),
                    answer(Source::Ai, &["ai"]),
                    answer(Source::User, &["mine"]),
                ],
                &[],
            ),
            question(2, vec![answer(Source::Ai, &["ai only"])], &[]),
            question(3, Vec::new(), &[]),
            question(4, vec![with_group], &[]),
        ];
        let mut section = content(list);
        section.answer_groups = vec![AnswerGroup {
            questions: vec![4, 5],
            accepted_set: vec!["a".to_owned(), "b".to_owned()],
            order: AnswerOrder::Any,
        }];
        let group_id = Uuid::now_v7();
        let answer_group_id = Uuid::now_v7();
        let ids = Ids {
            groups: &[group_id],
            answer_groups: &[answer_group_id],
        };
        let preview = build(Skill::Listening, 7, &section, ids, &[]);
        let value = serde_json::to_value(&preview).unwrap();
        assert_eq!(value["revision"], 7);
        assert_eq!(value["skill"], "listening");
        assert_eq!(
            value["questions"][0]["answers"],
            json!({
                "effective": {"source": "user", "accepted": ["mine"], "group": null},
                "ai": {"accepted": ["ai"]},
                "user": {"accepted": ["mine"]},
            })
        );
        assert_eq!(
            value["questions"][1]["answers"]["effective"]["source"],
            "ai"
        );
        assert_eq!(value["questions"][2]["answers"]["effective"], json!(null));
        assert_eq!(
            value["questions"][3]["answers"]["effective"]["group"],
            json!({"id": answer_group_id, "questions": [4, 5], "accepted_set": ["a", "b"], "order": "any"})
        );
        assert_eq!(value["parts"][0]["groups"][0]["id"], json!(group_id));
        assert_eq!(value["parts"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn f01_r24_a_video_part_without_a_transcript_gets_a_hint_that_never_blocks() {
        let mut video = content(vec![question(
            1,
            vec![answer(Source::Original, &["x"])],
            &[],
        )]);
        video.audio.clear();
        video.embeds = vec![crate::domain::tree::Embed {
            part: 1,
            provider: "youtube".to_owned(),
            video_id: "dQw4w9WgXcQ".to_owned(),
        }];
        let ids = Ids {
            groups: &[Uuid::nil()],
            answer_groups: &[],
        };
        let shown = build(Skill::Listening, 1, &video, ids, &[]);
        assert_eq!(shown.parts[0].embed.as_ref().map(|e| e.part), Some(1));
        let hint = shown
            .warnings
            .iter()
            .find(|warning| warning.code == TRANSCRIPT_NEEDED)
            .expect("the hint");
        assert_eq!(hint.part, Some(1));
        assert!(!hint.blocks_completion());
        video.transcripts = vec![crate::domain::tree::Transcript {
            part: 1,
            source: crate::domain::tree::TranscriptSource::User,
            revision: 1,
            sentences: vec![crate::domain::tree::Sentence {
                text: "Hello.".to_owned(),
                speaker: None,
                start_ms: None,
                end_ms: None,
                underlined: false,
                words: Vec::new(),
            }],
        }];
        let shown = build(Skill::Listening, 1, &video, ids, &[]);
        assert!(shown.warnings.iter().all(|w| w.code != TRANSCRIPT_NEEDED));
    }

    #[test]
    fn f01_r09_a_rejected_file_blocks_completion_until_confirmed() {
        assert!(Warning::rejected(Some(2), None).blocks_completion());
        assert!(Warning::rejected(None, Some(3)).blocks_completion());
        assert!(!Warning::hint("PAGE_ROTATION_UNSURE", Some(1)).blocks_completion());
    }

    #[test]
    fn evidence_and_page_reference_come_from_the_stored_evidence() {
        let mut q = question(1, vec![answer(Source::Original, &["x"])], &[]);
        q.evidence = Some(Evidence {
            text: "the library".to_owned(),
            start_ms: Some(100),
            end_ms: Some(900),
            align_score: Some(0.5),
            page_number: Some(5),
            bbox: Some([0.1, 0.2, 0.3, 0.4]),
            sentence_seqs: vec![1],
        });
        let section = content(vec![q, question(2, Vec::new(), &[])]);
        let ids = Ids {
            groups: &[Uuid::nil()],
            answer_groups: &[],
        };
        let value = serde_json::to_value(build(Skill::Listening, 1, &section, ids, &[])).unwrap();
        assert_eq!(
            value["questions"][0]["evidence"],
            json!({"text": "the library", "start_ms": 100, "end_ms": 900, "align_score": 0.5})
        );
        assert_eq!(
            value["questions"][0]["page_ref"],
            json!({"page": 5, "bbox": [0.1, 0.2, 0.3, 0.4]})
        );
        assert!(value["questions"][1].get("evidence").is_none());
        assert!(value["questions"][1].get("page_ref").is_none());
    }
}
