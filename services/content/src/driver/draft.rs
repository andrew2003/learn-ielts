//! A `listening_section@1` answer of ai-media as the content tree of a draft section. Pure: the
//! ids of new questions come from the caller.

use serde_json::{Value, json};
use uuid::Uuid;

use crate::ai_media::ResultWarning;
use crate::domain::answers::Source;
use crate::domain::tree::{
    Answer, AnswerGroup, AnswerOrder, Group, Question, SectionContent, WordLimit,
};

pub const FLAG_NEEDS_CHECK_OCR: &str = "NEEDS_CHECK_OCR";
pub const UNKNOWN_KIND: &str = "unknown";
const NEEDS_CHECK: &str = "NEEDS_CHECK";

/// Which questions or groups a warning of the model's answer points at.
#[derive(Debug, Default)]
struct Marks {
    groups: Vec<usize>,
    questions: Vec<(usize, usize)>,
}

fn index_in(path: &str, open: &str) -> Option<usize> {
    let rest = path.strip_prefix(open)?;
    let end = rest.find(']')?;
    rest[..end].parse().ok()
}

/// Reads `groups[i]`, `groups[i].type`, `groups[i].questions[j]` and `...answer` paths of
/// `NEEDS_CHECK` warnings.
fn marks_of(warnings: &[ResultWarning]) -> Marks {
    let mut marks = Marks::default();
    for warning in warnings.iter().filter(|w| w.code == NEEDS_CHECK) {
        let Some(group) = index_in(&warning.path, "groups[") else {
            continue;
        };
        let after_group = warning
            .path
            .find(']')
            .map_or("", |end| &warning.path[end + 1..]);
        match index_in(after_group, ".questions[") {
            Some(question) => marks.questions.push((group, question)),
            None => marks.groups.push(group),
        }
    }
    marks
}

fn word_limit(value: &Value) -> Option<WordLimit> {
    Some(WordLimit {
        words: i32::try_from(value["words"].as_i64()?).ok()?,
        numbers: i32::try_from(value["numbers"].as_i64()?).ok()?,
    })
}

fn texts(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn answer_groups(output: &Value) -> Vec<AnswerGroup> {
    output["answer_groups"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| AnswerGroup {
                    questions: item["questions"]
                        .as_array()
                        .map(|numbers| {
                            numbers
                                .iter()
                                .filter_map(|n| n.as_i64().and_then(|n| i32::try_from(n).ok()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    accepted_set: texts(&item["accepted_set"]),
                    order: AnswerOrder::Any,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The draft content of one Listening section. The printed answers are `Original` variants; a
/// question whose answer must be approved, or that a warning points at, carries
/// `NEEDS_CHECK_OCR`. Questions the model could not find stay missing.
pub fn listening_content(
    output: &Value,
    warnings: &[ResultWarning],
    new_id: &mut dyn FnMut() -> Uuid,
) -> SectionContent {
    let marks = marks_of(warnings);
    let answer_groups = answer_groups(output);
    let mut groups = Vec::new();
    for (g, item) in output["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let kind = item["type"]
            .as_str()
            .filter(|kind| *kind != UNKNOWN_KIND)
            .unwrap_or(UNKNOWN_KIND)
            .to_owned();
        let group_flagged = kind == UNKNOWN_KIND || marks.groups.contains(&g);
        let part = i32::try_from(item["part"].as_i64().unwrap_or(1)).unwrap_or(1);
        let mut questions = Vec::new();
        for (q, entry) in item["questions"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let number = i32::try_from(entry["number"].as_i64().unwrap_or(0)).unwrap_or(0);
            let mut flag = group_flagged || marks.questions.contains(&(g, q));
            let answer = &entry["answer"];
            let mut answers = Vec::new();
            if answer.is_object() {
                if answer["approve"].as_bool() == Some(true) {
                    flag = true;
                }
                let accepted = texts(&answer["variants"]);
                if accepted.is_empty() {
                    flag = true;
                } else {
                    answers.push(Answer {
                        source: Source::Original,
                        accepted,
                        note: None,
                        created_by: None,
                        answer_group: answer_groups
                            .iter()
                            .position(|group| group.questions.contains(&number)),
                    });
                }
            }
            let body = match entry["options"].as_array() {
                Some(options) if !options.is_empty() => json!({"options": options}),
                _ => json!({}),
            };
            questions.push(Question {
                lineage_id: new_id(),
                number,
                part,
                question_type: kind.clone(),
                prompt: entry["prompt"].as_str().unwrap_or_default().to_owned(),
                body,
                word_limit: word_limit(&entry["word_limit"]),
                flags: if flag {
                    vec![FLAG_NEEDS_CHECK_OCR.to_owned()]
                } else {
                    Vec::new()
                },
                answers,
                evidence: None,
            });
        }
        groups.push(Group {
            part,
            position: i32::try_from(g + 1).unwrap_or(i32::MAX),
            kind,
            instruction: item["instruction"].as_str().unwrap_or_default().to_owned(),
            shared_text: item["shared_text"].as_str().map(str::to_owned),
            options: match &item["options"] {
                Value::Null => None,
                other => Some(other.clone()),
            },
            first_question: i32::try_from(item["first_question"].as_i64().unwrap_or(1))
                .unwrap_or(1),
            last_question: i32::try_from(item["last_question"].as_i64().unwrap_or(1)).unwrap_or(1),
            questions,
        });
    }
    SectionContent {
        audio: Vec::new(),
        groups,
        answer_groups,
        transcripts: Vec::new(),
        audio_edits: Vec::new(),
        embeds: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "groups": [
                {"position": 1, "part": 1, "type": "form_completion", "first_question": 1,
                 "last_question": 2, "instruction": "Write NO MORE THAN TWO WORDS",
                 "shared_text": null, "options": null,
                 "questions": [
                    {"number": 1, "part": 1, "prompt": "Name: ......", "options": null,
                     "word_limit": {"words": 2, "numbers": 0},
                     "answer": {"raw": "(the) library", "variants": ["the library", "library"], "approve": true}},
                    {"number": 2, "part": 1, "prompt": "Day: ......", "options": null,
                     "word_limit": null, "answer": {"raw": "Monday", "variants": ["Monday"], "approve": false}}]},
                {"position": 2, "part": 2, "type": "unknown", "first_question": 11, "last_question": 12,
                 "instruction": "?", "shared_text": null, "options": [{"letter": "A", "text": "x"}],
                 "questions": [
                    {"number": 11, "part": 2, "prompt": "p", "options": [{"letter": "A", "text": "x"}], "word_limit": null, "answer": null},
                    {"number": 12, "part": 2, "prompt": "q", "options": null, "word_limit": null,
                     "answer": {"raw": "A", "variants": ["A"], "approve": false}}]}
            ],
            "answer_groups": [{"questions": [11, 12], "accepted_set": ["A", "B"], "order": "any"}],
            "missing_questions": [3]
        })
    }

    fn content(warnings: &[ResultWarning]) -> SectionContent {
        listening_content(&sample(), warnings, &mut Uuid::now_v7)
    }

    #[test]
    fn f01_r03_ocr_output_maps_to_groups_questions_and_original_answers() {
        let content = content(&[]);
        assert_eq!(content.groups.len(), 2);
        let first = &content.groups[0];
        assert_eq!(
            (first.kind.as_str(), first.position, first.part),
            ("form_completion", 1, 1)
        );
        let q1 = &first.questions[0];
        assert_eq!(q1.answers[0].source, Source::Original);
        assert_eq!(q1.answers[0].accepted, ["the library", "library"]);
        assert_eq!(
            q1.word_limit,
            Some(WordLimit {
                words: 2,
                numbers: 0
            })
        );
        assert_eq!(q1.body, json!({}));
        assert_eq!(content.answer_groups.len(), 1);
        assert_eq!(content.answer_groups[0].order, AnswerOrder::Any);
        let second = &content.groups[1];
        assert_eq!(second.questions[1].answers[0].answer_group, Some(0));
        assert_eq!(first.questions[1].answers[0].answer_group, None);
        assert_eq!(
            second.questions[0].body,
            json!({"options": [{"letter": "A", "text": "x"}]})
        );
        assert!(second.questions[0].answers.is_empty());
    }

    #[test]
    fn f01_r18_variants_wait_for_approval() {
        let content = content(&[]);
        let flags = |g: usize, q: usize| content.groups[g].questions[q].flags.clone();
        assert_eq!(flags(0, 0), [FLAG_NEEDS_CHECK_OCR]);
        assert!(flags(0, 1).is_empty());
    }

    #[test]
    fn f01_r03_unknown_group_type_flags_every_question() {
        let content = content(&[]);
        assert_eq!(content.groups[1].kind, "unknown");
        for question in &content.groups[1].questions {
            assert_eq!(question.flags, [FLAG_NEEDS_CHECK_OCR]);
            assert_eq!(question.question_type, "unknown");
        }
    }

    #[test]
    fn f01_r26_needs_check_warnings_flag_the_question_or_the_group() {
        let warn = |path: &str| ResultWarning {
            path: path.to_owned(),
            code: "NEEDS_CHECK".to_owned(),
        };
        let one = content(&[warn("groups[0].questions[1].answer")]);
        assert_eq!(one.groups[0].questions[1].flags, [FLAG_NEEDS_CHECK_OCR]);
        let group = content(&[warn("groups[0]")]);
        assert!(
            group.groups[0]
                .questions
                .iter()
                .all(|q| !q.flags.is_empty())
        );
        let other = content(&[ResultWarning {
            path: "groups[0]".to_owned(),
            code: "MISSING_QUESTION".to_owned(),
        }]);
        assert!(other.groups[0].questions[1].flags.is_empty());
    }
}
