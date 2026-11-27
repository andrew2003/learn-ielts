//! The exam-safe copy of a section that `practice` keeps for an attempt. The shape is written
//! out field by field: nothing is copied by name or by `flatten`, so an answer, an accepted set,
//! evidence, a transcript, a word or a flag can never get in by accident.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use uuid::Uuid;

use super::playback::{PlaybackPlan, Segment, plan};
use super::tree::SectionContent;

#[derive(Debug, Serialize)]
pub struct PartOut {
    pub part: i32,
    pub title: String,
}

#[derive(Debug, Serialize)]
pub struct AudioOut {
    pub part: i32,
    pub media_id: Uuid,
    /// On the play timeline: what the learner hears.
    pub duration_ms: i64,
    pub sha256: String,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Serialize)]
pub struct WordLimitOut {
    pub words: i32,
    pub numbers: i32,
}

/// The exam-safe part of an answer group: which questions it covers and whether the order
/// matters. Never its accepted set.
#[derive(Debug, Serialize)]
pub struct GroupOut {
    pub id: Uuid,
    pub questions: Vec<i32>,
    pub order: &'static str,
}

#[derive(Debug, Serialize)]
pub struct QuestionOut {
    pub id: Uuid,
    pub number: i32,
    pub part: i32,
    pub question_type: String,
    pub prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word_limit: Option<WordLimitOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupOut>,
}

#[derive(Debug, Serialize)]
pub struct SnapshotOut {
    pub version_id: Uuid,
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub skill: &'static str,
    pub parts: Vec<PartOut>,
    pub audio: Vec<AudioOut>,
    pub questions: Vec<QuestionOut>,
}

/// What the builder needs besides the tree.
pub struct Ids<'a> {
    pub version_id: Uuid,
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub skill: &'static str,
    /// The stored id of each question of the version, by number.
    pub question_ids: &'a BTreeMap<i32, Uuid>,
    /// The stored id of each answer group, in the order of `content.answer_groups`.
    pub answer_group_ids: &'a [Uuid],
    /// The SHA-256 of each audio file.
    pub file_hashes: &'a BTreeMap<Uuid, String>,
}

/// The snapshot, or `None` when a question or a file has no stored id or hash (the data does not
/// hold together, so nothing is served).
pub fn build(content: &SectionContent, ids: &Ids<'_>) -> Option<SnapshotOut> {
    let mut questions = Vec::new();
    for group in &content.groups {
        for question in &group.questions {
            let answer_group = content
                .answer_groups
                .iter()
                .zip(ids.answer_group_ids)
                .find(|(candidate, _)| candidate.questions.contains(&question.number));
            questions.push(QuestionOut {
                id: *ids.question_ids.get(&question.number)?,
                number: question.number,
                part: question.part,
                question_type: question.question_type.clone(),
                prompt: question.prompt.clone(),
                word_limit: question.word_limit.map(|limit| WordLimitOut {
                    words: limit.words,
                    numbers: limit.numbers,
                }),
                group: answer_group.map(|(candidate, id)| GroupOut {
                    id: *id,
                    questions: candidate.questions.clone(),
                    order: candidate.order.as_str(),
                }),
            });
        }
    }
    questions.sort_by_key(|question| question.number);
    let parts: BTreeSet<i32> = questions.iter().map(|question| question.part).collect();
    let mut audio = Vec::new();
    for part in &parts {
        let first = content
            .audio
            .iter()
            .filter(|file| file.part == *part)
            .min_by_key(|file| file.position);
        let Some(file) = first else { continue };
        let PlaybackPlan {
            play_duration_ms,
            segments,
            ..
        } = plan(&content.audio, &content.audio_edits, *part);
        audio.push(AudioOut {
            part: *part,
            media_id: file.file_id,
            duration_ms: play_duration_ms,
            sha256: ids.file_hashes.get(&file.file_id)?.clone(),
            segments,
        });
    }
    Some(SnapshotOut {
        version_id: ids.version_id,
        test_id: ids.test_id,
        section_id: ids.section_id,
        skill: ids.skill,
        parts: parts
            .into_iter()
            .map(|part| PartOut {
                part,
                title: format!("Part {part}"),
            })
            .collect(),
        audio,
        questions,
    })
}
