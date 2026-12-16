//! The content of one section version as a tree, and the rules it must satisfy before it is
//! stored. The same type is what the store takes in and what it gives back.

use std::collections::{BTreeMap, BTreeSet};

use common::problem::FieldError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::answers::Source;
use super::canon::hash_json;

pub const MAX_QUESTIONS: usize = 300;
pub const MAX_GROUPS: usize = 60;
pub const MAX_SENTENCES: usize = 5_000;
pub const MAX_WORDS_PER_SENTENCE: usize = 500;
pub const MAX_BODY_BYTES: usize = 16 * 1024;
pub const MAX_VARIANTS: usize = 20;
pub const MAX_VARIANT_CHARS: usize = 200;
pub const MAX_NOTE_CHARS: usize = 500;
pub const MAX_SHARED_TEXT_CHARS: usize = 20_000;
pub const MAX_FLAGS: usize = 20;
pub const QUESTIONS_PER_EXAM_SECTION: i32 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skill {
    Listening,
    Reading,
    Writing,
    Speaking,
}

impl Skill {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Listening => "listening",
            Self::Reading => "reading",
            Self::Writing => "writing",
            Self::Speaking => "speaking",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "listening" => Some(Self::Listening),
            "reading" => Some(Self::Reading),
            "writing" => Some(Self::Writing),
            "speaking" => Some(Self::Speaking),
            _ => None,
        }
    }

    /// How many numbered questions a complete section has; `None` when numbering is free.
    pub fn expected_questions(self) -> Option<i32> {
        match self {
            Self::Listening | Self::Reading => Some(QUESTIONS_PER_EXAM_SECTION),
            Self::Writing | Self::Speaking => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptSource {
    Book,
    Stt,
    User,
}

impl TranscriptSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Book => "book",
            Self::Stt => "stt",
            Self::User => "user",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "book" => Some(Self::Book),
            "stt" => Some(Self::Stt),
            "user" => Some(Self::User),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditKind {
    Cut,
    Silence,
}

impl EditKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cut => "cut",
            Self::Silence => "silence",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "cut" => Some(Self::Cut),
            "silence" => Some(Self::Silence),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerOrder {
    Any,
    Fixed,
}

impl AnswerOrder {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Fixed => "fixed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "any" => Some(Self::Any),
            "fixed" => Some(Self::Fixed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SectionContent {
    pub audio: Vec<AudioFile>,
    pub groups: Vec<Group>,
    pub answer_groups: Vec<AnswerGroup>,
    pub transcripts: Vec<Transcript>,
    pub audio_edits: Vec<AudioEdit>,
    /// Videos that are only embedded, one per part at most.
    #[serde(default)]
    pub embeds: Vec<Embed>,
}

/// A video shown instead of an audio file. Only its id is kept: nothing is downloaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Embed {
    pub part: i32,
    pub provider: String,
    pub video_id: String,
}

/// The only provider of an embed.
pub const EMBED_YOUTUBE: &str = "youtube";

/// One file of a part. Files of a part are laid end to end, in `position` order, on the source
/// timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioFile {
    pub part: i32,
    pub position: i32,
    pub file_id: Uuid,
    pub duration_ms: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub part: i32,
    pub position: i32,
    pub kind: String,
    pub instruction: String,
    pub shared_text: Option<String>,
    pub options: Option<Value>,
    pub first_question: i32,
    pub last_question: i32,
    pub questions: Vec<Question>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordLimit {
    pub words: i32,
    pub numbers: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    /// The same on every version of "the same" question.
    pub lineage_id: Uuid,
    pub number: i32,
    pub part: i32,
    pub question_type: String,
    pub prompt: String,
    pub body: Value,
    pub word_limit: Option<WordLimit>,
    pub flags: Vec<String>,
    pub answers: Vec<Answer>,
    pub evidence: Option<Evidence>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub source: Source,
    pub accepted: Vec<String>,
    pub note: Option<String>,
    pub created_by: Option<Uuid>,
    /// Index into `SectionContent::answer_groups`.
    pub answer_group: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnswerGroup {
    pub questions: Vec<i32>,
    pub accepted_set: Vec<String>,
    pub order: AnswerOrder,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub text: String,
    pub start_ms: Option<i32>,
    pub end_ms: Option<i32>,
    pub align_score: Option<f32>,
    pub page_number: Option<i32>,
    pub bbox: Option<[f64; 4]>,
    pub sentence_seqs: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub part: i32,
    pub source: TranscriptSource,
    pub revision: i32,
    pub sentences: Vec<Sentence>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sentence {
    pub text: String,
    pub speaker: Option<String>,
    pub start_ms: Option<i32>,
    pub end_ms: Option<i32>,
    pub underlined: bool,
    pub words: Vec<Word>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start_ms: i32,
    pub end_ms: i32,
    pub confidence: Option<f32>,
}

/// A play instruction. A cut keeps `[start_ms, end_ms)`; a silence of `duration_ms` is inserted
/// at `at_ms`. The audio file itself is never changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioEdit {
    pub part: i32,
    pub seq: i32,
    pub kind: EditKind,
    pub start_ms: Option<i32>,
    pub end_ms: Option<i32>,
    pub at_ms: Option<i32>,
    pub duration_ms: Option<i32>,
    pub undone: bool,
}

impl SectionContent {
    pub fn question_count(&self) -> usize {
        self.groups.iter().map(|group| group.questions.len()).sum()
    }

    /// Every list in the order the store gives it back.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.audio.sort_by_key(|file| (file.part, file.position));
        self.groups
            .sort_by_key(|group| (group.part, group.position));
        for group in &mut self.groups {
            group.questions.sort_by_key(|question| question.number);
            for question in &mut group.questions {
                question.answers.sort_by_key(|answer| answer.source);
            }
        }
        self.transcripts
            .sort_by_key(|transcript| (transcript.part, transcript.source));
        self.audio_edits.sort_by_key(|edit| (edit.part, edit.seq));
        self.embeds.sort_by_key(|embed| embed.part);
        self
    }

    /// Question numbers 1..=40 that no question has (only for sections numbered 1..=40).
    pub fn missing_numbers(&self, skill: Skill) -> Vec<i32> {
        let Some(total) = skill.expected_questions() else {
            return Vec::new();
        };
        let present: BTreeSet<i32> = self
            .groups
            .iter()
            .flat_map(|group| group.questions.iter().map(|question| question.number))
            .collect();
        (1..=total).filter(|n| !present.contains(n)).collect()
    }
}

/// SHA-256 of what the learner sees of a question: type, prompt, body and word limit. A result
/// computed for one hash is dropped when the question has changed since.
pub fn question_hash(question: &Question) -> Vec<u8> {
    hash_json(&json!({
        "type": question.question_type,
        "prompt": question.prompt,
        "body": question.body,
        "word_limit": question.word_limit.map(|limit| json!({"words": limit.words, "numbers": limit.numbers})),
    }))
}

#[derive(Default)]
struct Errors(Vec<FieldError>);

impl Errors {
    fn add(&mut self, field: String, code: &str) {
        self.0.push(FieldError::new(&field, code));
    }
}

/// Total length of the source audio of a part, when every file of it has a known length.
fn part_duration(audio: &[AudioFile], part: i32) -> Option<i64> {
    let files: Vec<&AudioFile> = audio.iter().filter(|file| file.part == part).collect();
    if files.is_empty() {
        return None;
    }
    files.iter().try_fold(0i64, |sum, file| {
        file.duration_ms.map(|d| sum + i64::from(d))
    })
}

/// A pair of marks: both or none, `0 <= start < end`, and `end` inside the source audio.
fn check_marks(
    errors: &mut Errors,
    field: &str,
    start: Option<i32>,
    end: Option<i32>,
    limit: Option<i64>,
) {
    match (start, end) {
        (None, None) => {}
        (Some(start), Some(end)) => {
            if start < 0 || end <= start {
                errors.add(format!("{field}.end_ms"), "MARK_ORDER");
            } else if limit.is_some_and(|limit| i64::from(end) > limit) {
                errors.add(format!("{field}.end_ms"), "MARK_OUT_OF_RANGE");
            }
        }
        _ => errors.add(field.to_owned(), "INVALID"),
    }
}

/// The code of the first rule a list of accepted answers breaks.
pub fn variants_error(variants: &[String]) -> Option<&'static str> {
    if variants.is_empty() {
        Some("REQUIRED")
    } else if variants.len() > MAX_VARIANTS {
        Some("TOO_MANY_VARIANTS")
    } else if variants
        .iter()
        .any(|v| v.is_empty() || v.chars().count() > MAX_VARIANT_CHARS)
    {
        Some("INVALID")
    } else {
        None
    }
}

fn check_variants(errors: &mut Errors, field: &str, variants: &[String]) {
    if let Some(code) = variants_error(variants) {
        errors.add(field.to_owned(), code);
    }
}

fn is_slug(text: &str) -> bool {
    let mut chars = text.chars();
    let length = text.chars().count();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && (2..=40).contains(&length)
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Every rule that makes a tree storable. A gap in the numbers is not an error: an incomplete
/// section is kept and reported by [`SectionContent::missing_numbers`].
pub fn validate(skill: Skill, content: &SectionContent) -> Vec<FieldError> {
    let mut errors = Errors::default();
    if content.question_count() > MAX_QUESTIONS {
        errors.add("questions".to_owned(), "TOO_MANY");
    }
    if content.groups.len() > MAX_GROUPS {
        errors.add("groups".to_owned(), "TOO_MANY");
    }
    let sentence_total: usize = content.transcripts.iter().map(|t| t.sentences.len()).sum();
    if sentence_total > MAX_SENTENCES {
        errors.add("transcripts".to_owned(), "TOO_MANY");
    }
    if content.question_count() > MAX_QUESTIONS || content.groups.len() > MAX_GROUPS {
        return errors.0;
    }
    check_audio(&mut errors, content);
    check_groups(&mut errors, skill, content);
    check_answer_groups(&mut errors, content);
    check_transcripts(&mut errors, content);
    check_edits(&mut errors, content);
    errors.0
}

fn check_audio(errors: &mut Errors, content: &SectionContent) {
    let mut seen = BTreeSet::new();
    for (index, file) in content.audio.iter().enumerate() {
        let field = format!("audio[{index}]");
        if !(1..=4).contains(&file.part) {
            errors.add(format!("{field}.part"), "INVALID");
        }
        if file.position < 1 {
            errors.add(format!("{field}.position"), "INVALID");
        }
        if file.duration_ms.is_some_and(|d| d < 0) {
            errors.add(format!("{field}.duration_ms"), "INVALID");
        }
        if !seen.insert((file.part, file.position)) {
            errors.add(field, "DUPLICATE");
        }
    }
}

fn check_groups(errors: &mut Errors, skill: Skill, content: &SectionContent) {
    let mut numbers = BTreeSet::new();
    let mut positions = BTreeSet::new();
    let mut covered: BTreeMap<i32, usize> = BTreeMap::new();
    for (g, group) in content.groups.iter().enumerate() {
        let field = format!("groups[{g}]");
        if !(1..=4).contains(&group.part) {
            errors.add(format!("{field}.part"), "INVALID");
        }
        if group.position < 1 || !positions.insert(group.position) {
            errors.add(format!("{field}.position"), "INVALID");
        }
        if !is_slug(&group.kind) {
            errors.add(format!("{field}.kind"), "INVALID");
        }
        if group
            .shared_text
            .as_ref()
            .is_some_and(|text| text.chars().count() > MAX_SHARED_TEXT_CHARS)
        {
            errors.add(format!("{field}.shared_text"), "TOO_LONG");
        }
        if group.first_question < 1 || group.first_question > group.last_question {
            errors.add(format!("{field}.first_question"), "INVALID");
        } else {
            for n in group.first_question..=group.last_question {
                if covered.insert(n, g).is_some_and(|other| other != g) {
                    errors.add(format!("{field}.first_question"), "GROUP_OVERLAP");
                    break;
                }
            }
        }
        for (q, question) in group.questions.iter().enumerate() {
            check_question(
                errors,
                skill,
                content,
                group,
                question,
                &format!("{field}.questions[{q}]"),
                &mut numbers,
            );
        }
    }
}

fn check_question(
    errors: &mut Errors,
    skill: Skill,
    content: &SectionContent,
    group: &Group,
    question: &Question,
    field: &str,
    numbers: &mut BTreeSet<i32>,
) {
    let in_range = match skill.expected_questions() {
        Some(total) => (1..=total).contains(&question.number),
        None => question.number >= 1,
    };
    if !in_range {
        errors.add(format!("{field}.number"), "OUT_OF_RANGE");
    } else if !numbers.insert(question.number) {
        errors.add(format!("{field}.number"), "DUPLICATE_NUMBER");
    }
    if question.number < group.first_question || question.number > group.last_question {
        errors.add(format!("{field}.number"), "NOT_IN_GROUP_RANGE");
    }
    if question.part != group.part {
        errors.add(format!("{field}.part"), "PART_MISMATCH");
    }
    if !is_slug(&question.question_type) {
        errors.add(format!("{field}.question_type"), "INVALID");
    }
    if question.prompt.chars().count() > MAX_SHARED_TEXT_CHARS {
        errors.add(format!("{field}.prompt"), "TOO_LONG");
    }
    match &question.body {
        Value::Object(_) => {
            if serde_json::to_vec(&question.body).map_or(true, |bytes| bytes.len() > MAX_BODY_BYTES)
            {
                errors.add(format!("{field}.body"), "BODY_TOO_LARGE");
            }
        }
        _ => errors.add(format!("{field}.body"), "BODY_NOT_OBJECT"),
    }
    if question
        .word_limit
        .is_some_and(|limit| limit.words < 0 || limit.numbers < 0)
    {
        errors.add(format!("{field}.word_limit"), "INVALID");
    }
    if question.flags.len() > MAX_FLAGS
        || question.flags.iter().any(|f| f.is_empty() || f.len() > 60)
    {
        errors.add(format!("{field}.flags"), "INVALID");
    }
    let mut sources = BTreeSet::new();
    for (a, answer) in question.answers.iter().enumerate() {
        let answer_field = format!("{field}.answers[{a}]");
        check_variants(
            errors,
            &format!("{answer_field}.accepted"),
            &answer.accepted,
        );
        if answer
            .note
            .as_ref()
            .is_some_and(|note| note.chars().count() > MAX_NOTE_CHARS)
        {
            errors.add(format!("{answer_field}.note"), "TOO_LONG");
        }
        if !sources.insert(answer.source) {
            errors.add(format!("{answer_field}.source"), "DUPLICATE");
        }
        if answer
            .answer_group
            .is_some_and(|index| index >= content.answer_groups.len())
        {
            errors.add(format!("{answer_field}.answer_group"), "INVALID");
        }
    }
    if let Some(evidence) = &question.evidence {
        let evidence_field = format!("{field}.evidence");
        check_marks(
            errors,
            &evidence_field,
            evidence.start_ms,
            evidence.end_ms,
            part_duration(&content.audio, question.part),
        );
        if evidence
            .align_score
            .is_some_and(|score| !(0.0..=1.0).contains(&score))
        {
            errors.add(format!("{evidence_field}.align_score"), "INVALID");
        }
        if evidence.page_number.is_some_and(|page| page < 1) {
            errors.add(format!("{evidence_field}.page_number"), "INVALID");
        }
        if evidence
            .bbox
            .is_some_and(|bbox| bbox.iter().any(|v| !(0.0..=1.0).contains(v)))
        {
            errors.add(format!("{evidence_field}.bbox"), "INVALID");
        }
    }
}

fn check_answer_groups(errors: &mut Errors, content: &SectionContent) {
    for (index, group) in content.answer_groups.iter().enumerate() {
        let field = format!("answer_groups[{index}]");
        let unique: BTreeSet<i32> = group.questions.iter().copied().collect();
        if group.questions.len() < 2 || unique.len() != group.questions.len() {
            errors.add(format!("{field}.questions"), "INVALID");
        }
        check_variants(
            errors,
            &format!("{field}.accepted_set"),
            &group.accepted_set,
        );
    }
}

fn check_transcripts(errors: &mut Errors, content: &SectionContent) {
    let mut seen = BTreeSet::new();
    for (t, transcript) in content.transcripts.iter().enumerate() {
        let field = format!("transcripts[{t}]");
        if !(1..=4).contains(&transcript.part) {
            errors.add(format!("{field}.part"), "INVALID");
        }
        if transcript.revision < 1 {
            errors.add(format!("{field}.revision"), "INVALID");
        }
        if !seen.insert((transcript.part, transcript.source)) {
            errors.add(field.clone(), "DUPLICATE");
        }
        let limit = part_duration(&content.audio, transcript.part);
        for (s, sentence) in transcript.sentences.iter().enumerate() {
            let sentence_field = format!("{field}.sentences[{s}]");
            check_marks(
                errors,
                &sentence_field,
                sentence.start_ms,
                sentence.end_ms,
                limit,
            );
            if sentence.words.len() > MAX_WORDS_PER_SENTENCE {
                errors.add(format!("{sentence_field}.words"), "TOO_MANY");
                continue;
            }
            for (w, word) in sentence.words.iter().enumerate() {
                check_marks(
                    errors,
                    &format!("{sentence_field}.words[{w}]"),
                    Some(word.start_ms),
                    Some(word.end_ms),
                    limit,
                );
                if word
                    .confidence
                    .is_some_and(|confidence| !(0.0..=1.0).contains(&confidence))
                {
                    errors.add(format!("{sentence_field}.words[{w}].confidence"), "INVALID");
                }
            }
        }
    }
}

fn check_edits(errors: &mut Errors, content: &SectionContent) {
    let mut seen = BTreeSet::new();
    for (index, edit) in content.audio_edits.iter().enumerate() {
        let field = format!("audio_edits[{index}]");
        if !(1..=4).contains(&edit.part) || edit.seq < 1 {
            errors.add(field.clone(), "INVALID");
        }
        if !seen.insert((edit.part, edit.seq)) {
            errors.add(field.clone(), "DUPLICATE");
        }
        let limit = part_duration(&content.audio, edit.part);
        match edit.kind {
            EditKind::Cut => {
                if edit.at_ms.is_some()
                    || edit.duration_ms.is_some()
                    || edit.start_ms.is_none()
                    || edit.end_ms.is_none()
                {
                    errors.add(field.clone(), "INVALID");
                }
                check_marks(errors, &field, edit.start_ms, edit.end_ms, limit);
            }
            EditKind::Silence => {
                if edit.start_ms.is_some()
                    || edit.end_ms.is_some()
                    || edit.at_ms.is_none_or(|at| at < 0)
                    || edit.duration_ms.is_none_or(|d| d < 0)
                {
                    errors.add(field.clone(), "INVALID");
                } else if let (Some(at), Some(limit)) = (edit.at_ms, limit)
                    && i64::from(at) > limit
                {
                    errors.add(format!("{field}.at_ms"), "MARK_OUT_OF_RANGE");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(number: i32, part: i32) -> Question {
        Question {
            lineage_id: Uuid::now_v7(),
            number,
            part,
            question_type: "form_completion".to_owned(),
            prompt: format!("Question {number}"),
            body: json!({}),
            word_limit: None,
            flags: Vec::new(),
            answers: vec![Answer {
                source: Source::Original,
                accepted: vec!["x".to_owned()],
                note: None,
                created_by: None,
                answer_group: None,
            }],
            evidence: None,
        }
    }

    fn group(first: i32, last: i32, part: i32, position: i32) -> Group {
        Group {
            part,
            position,
            kind: "form_completion".to_owned(),
            instruction: String::new(),
            shared_text: None,
            options: None,
            first_question: first,
            last_question: last,
            questions: (first..=last).map(|n| question(n, part)).collect(),
        }
    }

    fn content(groups: Vec<Group>) -> SectionContent {
        SectionContent {
            groups,
            ..SectionContent::default()
        }
    }

    fn codes(errors: &[FieldError]) -> Vec<(&str, &str)> {
        errors
            .iter()
            .map(|e| (e.field.as_str(), e.code.as_str()))
            .collect()
    }

    #[test]
    fn a_gap_is_reported_not_refused() {
        let mut tree = content(vec![group(1, 4, 1, 1)]);
        tree.groups[0].questions.retain(|q| q.number != 3);
        assert!(validate(Skill::Listening, &tree).is_empty());
        assert_eq!(tree.missing_numbers(Skill::Listening).len(), 37);
        assert!(tree.missing_numbers(Skill::Listening).contains(&3));
        assert!(tree.missing_numbers(Skill::Writing).is_empty());
    }

    #[test]
    fn duplicate_range_and_part_errors_name_the_field() {
        let mut tree = content(vec![group(1, 3, 1, 1), group(4, 6, 2, 2)]);
        tree.groups[0].questions[1].number = 1;
        tree.groups[1].questions[0].number = 9;
        tree.groups[1].questions[1].part = 3;
        let errors = validate(Skill::Listening, &tree);
        assert_eq!(
            codes(&errors),
            [
                ("groups[0].questions[1].number", "DUPLICATE_NUMBER"),
                ("groups[1].questions[0].number", "NOT_IN_GROUP_RANGE"),
                ("groups[1].questions[1].part", "PART_MISMATCH"),
            ]
        );
    }

    #[test]
    fn overlapping_groups_and_numbers_past_forty_are_refused() {
        let tree = content(vec![group(1, 5, 1, 1), group(5, 6, 1, 2)]);
        let errors = validate(Skill::Listening, &tree);
        assert!(codes(&errors).contains(&("groups[1].first_question", "GROUP_OVERLAP")));
        let tree = content(vec![group(39, 41, 4, 1)]);
        let errors = validate(Skill::Listening, &tree);
        assert!(codes(&errors).contains(&("groups[0].questions[2].number", "OUT_OF_RANGE")));
        assert!(validate(Skill::Writing, &tree).is_empty());
    }

    #[test]
    fn marks_must_be_ordered_and_inside_a_known_duration() {
        let mut tree = content(vec![group(1, 2, 1, 1)]);
        tree.audio = vec![AudioFile {
            part: 1,
            position: 1,
            file_id: Uuid::now_v7(),
            duration_ms: Some(10_000),
        }];
        let evidence = |start, end| Evidence {
            text: "t".to_owned(),
            start_ms: start,
            end_ms: end,
            align_score: None,
            page_number: None,
            bbox: None,
            sentence_seqs: Vec::new(),
        };
        tree.groups[0].questions[0].evidence = Some(evidence(Some(5), Some(5)));
        tree.groups[0].questions[1].evidence = Some(evidence(Some(9_000), Some(10_001)));
        let errors = validate(Skill::Listening, &tree);
        assert_eq!(
            codes(&errors),
            [
                ("groups[0].questions[0].evidence.end_ms", "MARK_ORDER"),
                (
                    "groups[0].questions[1].evidence.end_ms",
                    "MARK_OUT_OF_RANGE"
                ),
            ]
        );
        tree.audio[0].duration_ms = None;
        tree.groups[0].questions[0].evidence = None;
        assert!(validate(Skill::Listening, &tree).is_empty());
    }

    #[test]
    fn answers_and_bodies_are_bounded() {
        let mut tree = content(vec![group(1, 3, 1, 1)]);
        tree.groups[0].questions[0].answers[0].accepted =
            (0..21).map(|n| format!("v{n}")).collect();
        tree.groups[0].questions[1].body = json!({"text": "x".repeat(MAX_BODY_BYTES + 1)});
        tree.groups[0].questions[2].body = json!([1]);
        let errors = validate(Skill::Listening, &tree);
        assert_eq!(
            codes(&errors),
            [
                (
                    "groups[0].questions[0].answers[0].accepted",
                    "TOO_MANY_VARIANTS"
                ),
                ("groups[0].questions[1].body", "BODY_TOO_LARGE"),
                ("groups[0].questions[2].body", "BODY_NOT_OBJECT"),
            ]
        );
    }

    #[test]
    fn too_many_questions_are_refused() {
        let tree = content(vec![group(1, 301, 1, 1)]);
        let errors = validate(Skill::Writing, &tree);
        assert_eq!(codes(&errors), [("questions", "TOO_MANY")]);
    }

    #[test]
    fn normalized_orders_everything_and_the_hash_follows_what_the_learner_sees() {
        let mut tree = content(vec![group(3, 4, 2, 2), group(1, 2, 1, 1)]);
        tree.groups[1].questions.reverse();
        let tree = tree.normalized();
        assert_eq!(tree.groups[0].first_question, 1);
        assert_eq!(tree.groups[0].questions[0].number, 1);
        let mut changed = tree.groups[0].questions[0].clone();
        let before = question_hash(&changed);
        changed.answers.clear();
        changed.flags.push("NEEDS_CHECK".to_owned());
        assert_eq!(question_hash(&changed), before);
        changed.prompt.push('!');
        assert_ne!(question_hash(&changed), before);
    }
}
