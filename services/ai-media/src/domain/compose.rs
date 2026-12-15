//! `listening.compose`: one easy Part 1 lesson of a chosen level, as text. This file holds the rules
//! with no network: the level table, the input, the lesson, the mechanical check that every answer
//! is in its evidence, the text of the independent second call and the assembled output. The second
//! call never sees the key: a question whose answer it does not repeat is dropped.

use std::collections::BTreeSet;

use common::taxonomy::{Accent, ListeningContext, MAX_LABEL_CHARS, Topic, resolve_topic};
use serde::Deserialize;
use serde_json::{Value, json};

use super::codes::{JobCode, JobError};
use super::output::IssueEntry;
use super::shape::{Field, Shape};

pub const KIND: &str = "listening.compose";
pub const SCHEMA: &str = "listening_lesson@1";
pub const ORIGIN: &str = "ai_composed";

pub const ANSWER_NOT_IN_EVIDENCE: &str = "ANSWER_NOT_IN_EVIDENCE";
pub const OVER_WORD_LIMIT: &str = "OVER_WORD_LIMIT";
pub const DUPLICATE: &str = "DUPLICATE";
pub const TOO_MANY_NUMBERS: &str = "TOO_MANY_NUMBERS";
pub const SELF_CHECK_MISMATCH: &str = "SELF_CHECK_MISMATCH";
pub const BAD_EVIDENCE: &str = "BAD_EVIDENCE";
pub const SENTENCE_COUNT: &str = "SENTENCE_COUNT";
pub const BAD_SPEAKERS: &str = "BAD_SPEAKERS";
pub const TOO_FEW_QUESTIONS: &str = "TOO_FEW_QUESTIONS";

pub const MAX_SENTENCES: usize = 60;
pub const MAX_SENTENCE_CHARS: usize = 300;
pub const MAX_ANSWER_CHARS: usize = 40;
pub const MAX_QUESTIONS_PER_GROUP: usize = 12;
const MAX_GROUPS: usize = 4;
const MAX_SPEAKERS: usize = 2;
const MAX_PROMPT_CHARS: usize = 200;
const MAX_ACCEPTED: usize = 4;
const MAX_EVIDENCE: usize = 3;
const MAX_TITLE_CHARS: usize = 120;
const MAX_ID_CHARS: usize = 20;
const MAX_ROLE_CHARS: usize = 40;
const MAX_SOLVER_ANSWER_CHARS: usize = 200;

pub fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

/// What a level asks for. The self-correction count is guidance in the prompt, not a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelSpec {
    pub level: u32,
    pub min_sentences: usize,
    pub max_sentences: usize,
    pub questions: usize,
    pub max_number_answers: usize,
    /// 1 is ONE WORD AND/OR A NUMBER, 2 is NO MORE THAN TWO WORDS AND/OR A NUMBER.
    pub word_limit: u32,
    pub keep_min: usize,
    pub self_corrections: u32,
}

pub const LEVELS: [LevelSpec; 4] = [
    LevelSpec {
        level: 1,
        min_sentences: 12,
        max_sentences: 18,
        questions: 5,
        max_number_answers: 1,
        word_limit: 1,
        keep_min: 4,
        self_corrections: 0,
    },
    LevelSpec {
        level: 2,
        min_sentences: 18,
        max_sentences: 26,
        questions: 6,
        max_number_answers: 2,
        word_limit: 1,
        keep_min: 5,
        self_corrections: 0,
    },
    LevelSpec {
        level: 3,
        min_sentences: 26,
        max_sentences: 36,
        questions: 8,
        max_number_answers: 3,
        word_limit: 2,
        keep_min: 6,
        self_corrections: 1,
    },
    LevelSpec {
        level: 4,
        min_sentences: 36,
        max_sentences: 50,
        questions: 10,
        max_number_answers: 4,
        word_limit: 2,
        keep_min: 8,
        self_corrections: 2,
    },
];

pub fn level_spec(level: u32) -> Option<&'static LevelSpec> {
    LEVELS.iter().find(|spec| spec.level == level)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input {
    pub level: u32,
    pub topic: Option<Topic>,
    pub context: ListeningContext,
    pub accent: Accent,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInput {
    level: u32,
    topic: Option<String>,
    context: Option<String>,
    accent: Option<String>,
}

/// The job input. A code that is not on its list is refused; the defaults are a social dialogue in
/// a British accent.
pub fn parse_input(value: &Value) -> Result<Input, JobError> {
    let raw: RawInput = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
    level_spec(raw.level).ok_or_else(invalid)?;
    let topic = match raw.topic.as_deref() {
        None => None,
        Some(code) => Some(Topic::parse(code).ok_or_else(invalid)?),
    };
    let context = match raw.context.as_deref() {
        None | Some("social_dialogue") => ListeningContext::SocialDialogue,
        Some("social_monologue") => ListeningContext::SocialMonologue,
        Some(_) => return Err(invalid()),
    };
    let accent = match raw.accent.as_deref() {
        None | Some("british") => Accent::British,
        Some("american") => Accent::American,
        Some("australian") => Accent::Australian,
        Some(_) => return Err(invalid()),
    };
    Ok(Input {
        level: raw.level,
        topic,
        context,
        accent,
    })
}

/// The shape of the writer's reply. The topic may be asked of the model.
pub fn writer_shape() -> Shape {
    let text = |max_len| Shape::Str { max_len };
    Shape::Object(vec![
        Field::required("title", text(MAX_TITLE_CHARS)),
        Field::optional("topic", Shape::nullable(text(MAX_LABEL_CHARS))),
        Field::required(
            "speakers",
            Shape::array(
                Shape::Object(vec![
                    Field::required("id", text(MAX_ID_CHARS)),
                    Field::required("role", text(MAX_ROLE_CHARS)),
                ]),
                MAX_SPEAKERS,
            ),
        ),
        Field::required(
            "sentences",
            Shape::array(
                Shape::Object(vec![
                    Field::required("speaker", text(MAX_ID_CHARS)),
                    Field::required("text", text(MAX_SENTENCE_CHARS)),
                ]),
                MAX_SENTENCES,
            ),
        ),
        Field::required(
            "groups",
            Shape::array(
                Shape::Object(vec![
                    Field::required(
                        "type",
                        Shape::Enum(vec![
                            "form_completion",
                            "note_completion",
                            "sentence_completion",
                            "table_completion",
                        ]),
                    ),
                    Field::optional("instruction", text(MAX_PROMPT_CHARS)),
                    Field::required("word_limit", Shape::Int { min: 1, max: 3 }),
                    Field::required(
                        "questions",
                        Shape::array(
                            Shape::Object(vec![
                                Field::required("prompt", text(MAX_PROMPT_CHARS)),
                                Field::required("answer", text(MAX_ANSWER_CHARS)),
                                Field::optional(
                                    "accepted",
                                    Shape::array(text(MAX_ANSWER_CHARS), MAX_ACCEPTED),
                                ),
                                Field::required(
                                    "evidence",
                                    Shape::array(Shape::Int { min: 0, max: 999 }, MAX_EVIDENCE),
                                ),
                            ]),
                            MAX_QUESTIONS_PER_GROUP,
                        ),
                    ),
                ]),
                MAX_GROUPS,
            ),
        ),
    ])
}

/// The shape of the second call's reply: the answers it gave, by question number.
pub fn solver_shape() -> Shape {
    Shape::Object(vec![Field::required(
        "answers",
        Shape::array(
            Shape::Object(vec![
                Field::required("question", Shape::Int { min: 0, max: 9999 }),
                Field::required(
                    "answer",
                    Shape::Str {
                        max_len: MAX_SOLVER_ANSWER_CHARS,
                    },
                ),
            ]),
            MAX_QUESTIONS_PER_GROUP * MAX_GROUPS,
        ),
    )])
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Speaker {
    pub id: String,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LessonSentence {
    pub speaker: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LessonQuestion {
    pub prompt: String,
    pub answer: String,
    #[serde(default)]
    pub accepted: Vec<String>,
    pub evidence: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LessonGroup {
    #[serde(rename = "type")]
    pub kind: String,
    pub word_limit: u32,
    pub questions: Vec<LessonQuestion>,
}

/// A lesson as the writer wrote it or as it is stored: the same fields, whatever else a value
/// carries (numbers, indexes, `checks`) is ignored.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Lesson {
    pub title: String,
    #[serde(default)]
    pub topic: Option<String>,
    pub speakers: Vec<Speaker>,
    pub sentences: Vec<LessonSentence>,
    pub groups: Vec<LessonGroup>,
}

impl Lesson {
    pub fn from_value(value: &Value) -> Option<Self> {
        serde_json::from_value(value.clone()).ok()
    }
}

/// Lower case, every run of characters that are not letters or digits becomes one space.
pub fn normalise(text: &str) -> String {
    let spaced: String = text
        .chars()
        .flat_map(|c| {
            if c.is_alphanumeric() {
                c.to_lowercase().collect::<Vec<char>>()
            } else {
                vec![' ']
            }
        })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_number_token(token: &str) -> bool {
    token.chars().any(|c| c.is_ascii_digit())
        && token
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | '/' | '.' | ',' | ':' | '%'))
}

/// A number counts as one word, and so does a run of numbers (a phone number said in groups).
pub fn word_count(answer: &str) -> usize {
    let mut count = 0usize;
    let mut after_number = false;
    for token in answer.split_whitespace() {
        let number = is_number_token(token);
        if !(number && after_number) {
            count += 1;
        }
        after_number = number;
    }
    count
}

fn is_number_answer(answer: &str) -> bool {
    answer.chars().any(|c| c.is_ascii_digit())
}

fn appears_in(answer: &str, sentence: &str) -> bool {
    let wanted = normalise(answer);
    !wanted.is_empty() && format!(" {} ", normalise(sentence)).contains(&format!(" {wanted} "))
}

/// A question that passed the mechanical check, and where it sits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptQuestion {
    pub group: usize,
    /// The number the writer gave it, counted from 1 over all groups.
    pub original: usize,
    pub question: LessonQuestion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    pub question: usize,
    pub code: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checked {
    /// How many questions were looked at (the extras beyond the level's count are trimmed first).
    pub asked: usize,
    pub kept: Vec<KeptQuestion>,
    pub dropped: Vec<Dropped>,
    /// A problem of the lesson as a whole; the lesson is then dropped.
    pub lesson_issues: Vec<&'static str>,
}

impl Checked {
    /// Nothing wrong with the lesson and every question of the level kept.
    pub fn is_clean(&self, spec: &LevelSpec) -> bool {
        self.lesson_issues.is_empty()
            && self.dropped.is_empty()
            && self.kept.len() == spec.questions
    }
}

/// The mechanical check of a lesson against its level. Pure: the same lesson gives the same answer.
pub fn check_lesson(lesson: &Lesson, spec: &LevelSpec) -> Checked {
    let mut checked = Checked::default();
    if !(spec.min_sentences..=spec.max_sentences).contains(&lesson.sentences.len()) {
        checked.lesson_issues.push(SENTENCE_COUNT);
    }
    let speakers: BTreeSet<&str> = lesson
        .speakers
        .iter()
        .map(|speaker| speaker.id.as_str())
        .collect();
    if speakers.is_empty()
        || speakers.len() != lesson.speakers.len()
        || lesson
            .sentences
            .iter()
            .any(|sentence| !speakers.contains(sentence.speaker.as_str()))
    {
        checked.lesson_issues.push(BAD_SPEAKERS);
    }
    if !checked.lesson_issues.is_empty() {
        return checked;
    }

    let mut taken: BTreeSet<(String, usize)> = BTreeSet::new();
    let mut numbers = 0usize;
    let mut original = 0usize;
    'groups: for (group_at, group) in lesson.groups.iter().enumerate() {
        let limit = group.word_limit.min(spec.word_limit);
        for question in &group.questions {
            original += 1;
            if original > spec.questions {
                break 'groups;
            }
            checked.asked = original;
            let evidence: BTreeSet<usize> = question.evidence.iter().copied().collect();
            let code =
                if evidence.is_empty() || evidence.iter().any(|at| *at >= lesson.sentences.len()) {
                    Some(BAD_EVIDENCE)
                } else if !evidence
                    .iter()
                    .any(|at| appears_in(&question.answer, &lesson.sentences[*at].text))
                {
                    Some(ANSWER_NOT_IN_EVIDENCE)
                } else if word_count(&question.answer) > usize::try_from(limit).unwrap_or(1) {
                    Some(OVER_WORD_LIMIT)
                } else if evidence
                    .iter()
                    .any(|at| taken.contains(&(normalise(&question.answer), *at)))
                {
                    Some(DUPLICATE)
                } else if is_number_answer(&question.answer) && numbers >= spec.max_number_answers {
                    Some(TOO_MANY_NUMBERS)
                } else {
                    None
                };
            match code {
                Some(code) => checked.dropped.push(Dropped {
                    question: original,
                    code,
                }),
                None => {
                    for at in &evidence {
                        taken.insert((normalise(&question.answer), *at));
                    }
                    numbers += usize::from(is_number_answer(&question.answer));
                    checked.kept.push(KeptQuestion {
                        group: group_at,
                        original,
                        question: question.clone(),
                    });
                }
            }
        }
    }
    checked
}

fn limit_phrase(limit: u32) -> &'static str {
    if limit <= 1 {
        "ONE WORD AND/OR A NUMBER"
    } else {
        "NO MORE THAN TWO WORDS AND/OR A NUMBER"
    }
}

/// The instruction of a group, written by the code so that it always agrees with its word limit.
pub fn instruction_of(kind: &str, limit: u32) -> String {
    let lead = match kind {
        "note_completion" => "Complete the notes.",
        "sentence_completion" => "Complete the sentences.",
        "table_completion" => "Complete the table.",
        _ => "Complete the form.",
    };
    format!("{lead} Write {} for each answer.", limit_phrase(limit))
}

/// The one text part of the writer's request: only numbers and codes of the level.
pub fn writer_text(input: &Input, spec: &LevelSpec) -> String {
    let corrections = match spec.self_corrections {
        0 => "none".to_owned(),
        1 => "exactly one, where a speaker corrects a detail".to_owned(),
        n => format!("up to {n}, where a speaker corrects a detail"),
    };
    let topic = input.topic.map_or_else(
        || "choose one".to_owned(),
        |topic| topic.as_str().to_owned(),
    );
    format!(
        "Level: {}\nSetting: {}\nAccent of the speakers: {}\nTopic: {topic}\n\
         Sentences: {} to {}\nQuestions: exactly {}\nAnswers that are numbers: at most {}\n\
         Word limit: {}\nSelf-corrections: {corrections}\n",
        spec.level,
        input.context.as_str(),
        input.accent.as_str(),
        spec.min_sentences,
        spec.max_sentences,
        spec.questions,
        spec.max_number_answers,
        limit_phrase(spec.word_limit),
    )
}

/// The one text part of the second call: the conversation and the prompts of the surviving
/// questions with their word limit. It carries no answer, no accepted form and no evidence.
pub fn solver_text(lesson: &Lesson, kept: &[KeptQuestion], spec: &LevelSpec) -> String {
    let mut text = String::from("<<<TRANSCRIPT>>>\n");
    for sentence in &lesson.sentences {
        text.push_str(&format!(
            "{}: {}\n",
            super::trap_mark::plain(&sentence.speaker),
            super::trap_mark::plain(&sentence.text)
        ));
    }
    text.push_str("<<<END>>>\n<<<QUESTIONS>>>\n");
    for (at, item) in kept.iter().enumerate() {
        let limit = lesson.groups[item.group].word_limit.min(spec.word_limit);
        text.push_str(&format!(
            "Question {} (at most {} words): {}\n",
            at + 1,
            limit,
            super::trap_mark::plain(&item.question.prompt)
        ));
    }
    text.push_str("<<<END>>>");
    text
}

/// Keeps the questions whose answer the second call repeated: equal, after `normalise`, to the key
/// or to one of its accepted forms. A question it did not answer is a mismatch too.
pub fn apply_self_check(
    kept: Vec<KeptQuestion>,
    reply: &Value,
    dropped: &mut Vec<Dropped>,
) -> Vec<KeptQuestion> {
    let entries = reply
        .get("answers")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let answer_of = |number: usize| {
        entries
            .iter()
            .find(|entry| {
                entry.get("question").and_then(Value::as_u64) == u64::try_from(number).ok()
            })
            .and_then(|entry| entry.get("answer"))
            .and_then(Value::as_str)
            .map(normalise)
    };
    let mut agreed = Vec::new();
    for (at, item) in kept.into_iter().enumerate() {
        let given = answer_of(at + 1);
        let agrees = given.is_some_and(|given| {
            !given.is_empty()
                && std::iter::once(&item.question.answer)
                    .chain(item.question.accepted.iter())
                    .any(|accepted| normalise(accepted) == given)
        });
        if agrees {
            agreed.push(item);
        } else {
            dropped.push(Dropped {
                question: item.original,
                code: SELF_CHECK_MISMATCH,
            });
        }
    }
    dropped.sort_by_key(|entry| entry.question);
    agreed
}

pub struct Assembled {
    pub output: Value,
    pub warn_topic: bool,
}

/// The `listening_lesson@1` output of a lesson that kept enough questions.
pub fn assemble(
    lesson: &Lesson,
    spec: &LevelSpec,
    input: &Input,
    kept: &[KeptQuestion],
    checked: &Checked,
) -> Assembled {
    let mut number = 0usize;
    let mut groups = Vec::new();
    for (group_at, group) in lesson.groups.iter().enumerate() {
        let questions: Vec<Value> = kept
            .iter()
            .filter(|item| item.group == group_at)
            .map(|item| {
                number += 1;
                let mut evidence: Vec<usize> = item.question.evidence.clone();
                evidence.sort_unstable();
                evidence.dedup();
                json!({"number": number, "prompt": item.question.prompt.trim(),
                    "answer": item.question.answer.trim(), "accepted": accepted_of(&item.question),
                    "evidence": evidence})
            })
            .collect();
        if questions.is_empty() {
            continue;
        }
        let limit = group.word_limit.min(spec.word_limit);
        groups.push(
            json!({"type": group.kind, "instruction": instruction_of(&group.kind, limit),
            "word_limit": limit, "questions": questions}),
        );
    }
    let topic = match input.topic {
        Some(topic) => Some(topic),
        None => lesson.topic.as_deref().and_then(|label| {
            let resolved = resolve_topic(label);
            (!resolved.needs_check).then_some(resolved.value)
        }),
    };
    let speakers: Vec<Value> = lesson
        .speakers
        .iter()
        .map(|speaker| json!({"id": speaker.id, "role": speaker.role}))
        .collect();
    let sentences: Vec<Value> = lesson
        .sentences
        .iter()
        .enumerate()
        .map(|(index, sentence)| {
            json!({"index": index, "speaker": sentence.speaker, "text": sentence.text.trim()})
        })
        .collect();
    let dropped: Vec<Value> = checked
        .dropped
        .iter()
        .map(|entry| json!({"question": entry.question, "code": entry.code}))
        .collect();
    let mut output = json!({
        "origin": ORIGIN, "level": spec.level, "part": 1,
        "context": input.context.as_str(), "accent": input.accent.as_str(),
        "title": lesson.title.trim(), "speakers": speakers, "sentences": sentences,
        "groups": groups,
        "checks": {"asked": checked.asked, "kept": kept.len(), "dropped": dropped},
    });
    if let (Some(topic), Some(object)) = (topic, output.as_object_mut()) {
        object.insert("topic".to_owned(), json!(topic.as_str()));
    }
    Assembled {
        output,
        warn_topic: topic.is_none(),
    }
}

fn accepted_of(question: &LessonQuestion) -> Vec<String> {
    let key = normalise(&question.answer);
    let mut seen = BTreeSet::new();
    question
        .accepted
        .iter()
        .map(|form| form.trim().to_owned())
        .filter(|form| !form.is_empty() && normalise(form) != key && seen.insert(normalise(form)))
        .collect()
}

/// The codes that explain a dropped lesson, as paths and codes only.
pub fn issues_of(checked: &Checked, too_few: bool) -> Vec<IssueEntry> {
    let mut issues: Vec<IssueEntry> = checked
        .lesson_issues
        .iter()
        .map(|code| IssueEntry {
            path: String::new(),
            code,
        })
        .collect();
    issues.extend(checked.dropped.iter().map(|entry| IssueEntry {
        path: format!("questions[{}]", entry.question),
        code: entry.code,
    }));
    if too_few {
        issues.push(IssueEntry {
            path: String::new(),
            code: TOO_FEW_QUESTIONS,
        });
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sentence(speaker: &str, text: &str) -> LessonSentence {
        LessonSentence {
            speaker: speaker.to_owned(),
            text: text.to_owned(),
        }
    }

    fn question(answer: &str, evidence: &[usize]) -> LessonQuestion {
        LessonQuestion {
            prompt: "Surname: ____".to_owned(),
            answer: answer.to_owned(),
            accepted: Vec::new(),
            evidence: evidence.to_vec(),
        }
    }

    fn lesson(count: usize, questions: Vec<LessonQuestion>) -> Lesson {
        let mut sentences: Vec<LessonSentence> = (0..count)
            .map(|n| {
                sentence(
                    if n % 2 == 0 { "A" } else { "B" },
                    &format!("Filler sentence {n}."),
                )
            })
            .collect();
        sentences[1] = sentence("B", "My surname is Brown, B R O W N.");
        sentences[2] = sentence("A", "The class starts on 14 March at 7.30.");
        sentences[3] = sentence("B", "My phone number is 07700 900123.");
        Lesson {
            title: "Enrolment".to_owned(),
            topic: Some("education".to_owned()),
            speakers: vec![
                Speaker {
                    id: "A".to_owned(),
                    role: "clerk".to_owned(),
                },
                Speaker {
                    id: "B".to_owned(),
                    role: "customer".to_owned(),
                },
            ],
            sentences,
            groups: vec![LessonGroup {
                kind: "form_completion".to_owned(),
                word_limit: 1,
                questions,
            }],
        }
    }

    fn level(n: u32) -> &'static LevelSpec {
        level_spec(n).unwrap()
    }

    #[test]
    fn f03_r04_normalise_and_word_count() {
        assert_eq!(normalise("  Brown, B-R-O-W-N! "), "brown b r o w n");
        assert_eq!(word_count("Brown"), 1);
        assert_eq!(word_count("14 March"), 2);
        assert_eq!(word_count("07700 900123"), 1);
        assert_eq!(word_count("B-R-O-W-N"), 1);
        assert_eq!(word_count("North Gate"), 2);
        assert!(is_number_answer("7.30"));
        assert!(!is_number_answer("Brown"));
    }

    #[test]
    fn f03_r04_a_good_lesson_keeps_every_question() {
        let good = lesson(
            14,
            vec![
                question("Brown", &[1]),
                question("March", &[2]),
                question("Filler", &[4]),
                question("sentence", &[5]),
                question("07700 900123", &[3]),
            ],
        );
        let checked = check_lesson(&good, level(1));
        assert_eq!(checked.asked, 5);
        assert!(checked.is_clean(level(1)), "{checked:?}");
    }

    #[test]
    fn f03_r04_each_failure_has_its_code() {
        let mut bad = lesson(
            14,
            vec![
                question("Brown", &[99]),
                question("Smith", &[1]),
                question("North Gate", &[1]),
                question("Brown", &[1]),
                question("March", &[2]),
                question("Extra", &[4]),
            ],
        );
        bad.sentences[1].text = "My surname is Brown North Gate.".to_owned();
        let checked = check_lesson(&bad, level(1));
        let codes: Vec<(usize, &str)> = checked
            .dropped
            .iter()
            .map(|d| (d.question, d.code))
            .collect();
        assert_eq!(
            codes,
            [
                (1, BAD_EVIDENCE),
                (2, ANSWER_NOT_IN_EVIDENCE),
                (3, OVER_WORD_LIMIT)
            ]
        );
        assert_eq!(checked.asked, 5);
        let kept: Vec<usize> = checked.kept.iter().map(|k| k.original).collect();
        assert_eq!(kept, [4, 5]);

        let again = lesson(
            14,
            vec![
                question("Brown", &[1]),
                question("brown", &[1]),
                question("14", &[2]),
                question("7.30", &[2]),
            ],
        );
        let checked = check_lesson(&again, level(1));
        let codes: Vec<(usize, &str)> = checked
            .dropped
            .iter()
            .map(|d| (d.question, d.code))
            .collect();
        assert_eq!(codes, [(2, DUPLICATE), (4, TOO_MANY_NUMBERS)]);
    }

    #[test]
    fn f03_r04_the_level_table_decides_the_sentence_count() {
        for spec in LEVELS {
            let q = vec![question("Brown", &[1])];
            let below = check_lesson(&lesson(spec.min_sentences - 1, q.clone()), &spec);
            let above = check_lesson(&lesson(spec.max_sentences + 1, q.clone()), &spec);
            assert_eq!(
                below.lesson_issues,
                [SENTENCE_COUNT],
                "level {}",
                spec.level
            );
            assert_eq!(
                above.lesson_issues,
                [SENTENCE_COUNT],
                "level {}",
                spec.level
            );
            for count in [spec.min_sentences, spec.max_sentences] {
                let inside = check_lesson(&lesson(count, q.clone()), &spec);
                assert!(inside.lesson_issues.is_empty(), "level {}", spec.level);
            }
        }
    }

    #[test]
    fn f03_r04_an_undeclared_speaker_drops_the_lesson() {
        let mut bad = lesson(14, vec![question("Brown", &[1])]);
        bad.sentences[5].speaker = "C".to_owned();
        assert_eq!(check_lesson(&bad, level(1)).lesson_issues, [BAD_SPEAKERS]);
    }

    #[test]
    fn f03_r04_self_check_compares_after_normalising_and_never_shows_the_key() {
        let mut good = lesson(
            14,
            vec![
                question("Brown", &[1]),
                question("March", &[2]),
                question("Filler", &[4]),
            ],
        );
        good.groups[0].questions[1].accepted = vec!["14 March".to_owned()];
        let checked = check_lesson(&good, level(1));
        let text = solver_text(&good, &checked.kept, level(1));
        assert!(text.contains("Question 1 (at most 1 words): Surname: ____"));
        assert!(!text.contains("accepted") && !text.contains("evidence"));
        let reply = json!({"answers": [
            {"question": 1, "answer": " brown. "}, {"question": 2, "answer": "14 March"}]});
        let mut dropped = Vec::new();
        let agreed = apply_self_check(checked.kept, &reply, &mut dropped);
        assert_eq!(agreed.len(), 2);
        assert_eq!(
            dropped,
            vec![Dropped {
                question: 3,
                code: SELF_CHECK_MISMATCH
            }]
        );
    }

    #[test]
    fn f03_r04_input_is_checked_and_has_defaults() {
        let input = parse_input(&json!({"level": 2})).unwrap();
        assert_eq!(input.context, ListeningContext::SocialDialogue);
        assert_eq!(input.accent, Accent::British);
        assert_eq!(input.topic, None);
        for bad in [
            json!({"level": 0}),
            json!({"level": 5}),
            json!({"level": 1, "topic": "cooking"}),
            json!({"level": 1, "context": "academic_lecture"}),
            json!({"level": 1, "accent": "other"}),
            json!({"level": 1, "text": "x"}),
            json!({}),
        ] {
            assert_eq!(parse_input(&bad), Err(invalid()), "{bad}");
        }
    }

    #[test]
    fn f03_r04_writer_shape_accepts_its_example() {
        let shape = writer_shape();
        assert!(shape.check(&shape.example()).is_ok());
        assert!(solver_shape().check(&solver_shape().example()).is_ok());
    }
}
