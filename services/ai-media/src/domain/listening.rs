//! The Listening section as the model reads it from the pages, and the rules that turn that
//! reading into `listening_section@1`. Pure functions: nothing here reads a file, the network or
//! a database. The model's numbers are tolerant on purpose and judged here.

use serde_json::{Value, json};

use super::answer_key::{AnswerIssue, split_variants};
use super::output::{NEEDS_CHECK, Warning};
use super::shape::{Field, Shape};

pub const KIND: &str = "import.ocr";
pub const SCHEMA: &str = "listening_section@1";
pub const QUESTIONS: i64 = 40;
pub const QUESTIONS_PER_PART: i64 = 10;
pub const UNKNOWN_TYPE: &str = "unknown";
pub const MAX_EITHER_ORDER: usize = 6;

pub const LISTENING_GROUP_TYPES: [&str; 10] = [
    "form_completion",
    "note_completion",
    "multiple_choice",
    "multiple_choice_many",
    "map_labelling",
    "short_answer",
    "matching",
    "sentence_completion",
    "table_completion",
    "diagram_labelling",
];

/// The types whose instruction carries a word limit.
const LIMITED_TYPES: [&str; 6] = [
    "form_completion",
    "note_completion",
    "short_answer",
    "sentence_completion",
    "table_completion",
    "diagram_labelling",
];

pub const NO_ANSWER: &str = "NO_ANSWER";
pub const MISSING_QUESTION: &str = "MISSING_QUESTION";
pub const DUPLICATE_QUESTION: &str = "DUPLICATE_QUESTION";
pub const QUESTION_OUT_OF_RANGE: &str = "QUESTION_OUT_OF_RANGE";
pub const ANSWER_WITHOUT_QUESTION: &str = "ANSWER_WITHOUT_QUESTION";
pub const VARIANTS_TO_APPROVE: &str = "VARIANTS_TO_APPROVE";

fn number() -> Shape {
    Shape::Int { min: 0, max: 9999 }
}

fn options() -> Shape {
    Shape::nullable(Shape::array(
        Shape::Object(vec![
            Field::required("letter", Shape::Str { max_len: 3 }),
            Field::required("text", Shape::Str { max_len: 300 }),
        ]),
        12,
    ))
}

/// What the model must return.
pub fn model_shape() -> Shape {
    let question = Shape::Object(vec![
        Field::required("number", number()),
        Field::required("prompt", Shape::Str { max_len: 1000 }),
        Field::required("options", options()),
    ]);
    let group = Shape::Object(vec![
        Field::required("type", Shape::Str { max_len: 40 }),
        Field::required("first_question", number()),
        Field::required("last_question", number()),
        Field::required("instruction", Shape::Str { max_len: 1000 }),
        Field::required("shared_text", Shape::nullable(Shape::Str { max_len: 6000 })),
        Field::required("options", options()),
        Field::required("questions", Shape::array(question, 60)),
    ]);
    let answer = Shape::Object(vec![
        Field::required("number", number()),
        Field::required("raw", Shape::Str { max_len: 400 }),
    ]);
    Shape::Object(vec![
        Field::required("groups", Shape::array(group, 24)),
        Field::required("answers", Shape::array(answer, 100)),
        Field::required(
            "either_order",
            Shape::array(Shape::array(number(), MAX_EITHER_ORDER), 10),
        ),
    ])
}

/// The part of a question number: ten questions to a part. A number outside 1..=40 counts as
/// the nearest end.
fn part_of(number: i64) -> i64 {
    (number.clamp(1, QUESTIONS) - 1) / QUESTIONS_PER_PART + 1
}

/// The word limit written in an instruction, for example `NO MORE THAN TWO WORDS AND/OR A
/// NUMBER` gives two words and one number. Nothing found gives `None`.
pub fn parse_word_limit(instruction: &str) -> Option<(i64, i64)> {
    let upper = instruction.to_uppercase();
    let tokens: Vec<&str> = upper
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();
    let words = tokens.windows(2).find_map(|pair| {
        if pair[1] != "WORD" && pair[1] != "WORDS" {
            return None;
        }
        match pair[0] {
            "ONE" | "1" => Some(1),
            "TWO" | "2" => Some(2),
            "THREE" | "3" => Some(3),
            "FOUR" | "4" => Some(4),
            "FIVE" | "5" => Some(5),
            _ => None,
        }
    })?;
    let numbers = i64::from(tokens.contains(&"NUMBER"));
    Some((words, numbers))
}

struct Question {
    number: i64,
    prompt: String,
    options: Value,
}

struct Group {
    kind: String,
    first: i64,
    last: i64,
    instruction: String,
    shared_text: Value,
    options: Value,
    questions: Vec<Question>,
}

fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn warn(warnings: &mut Vec<Warning>, path: String, code: &str) {
    warnings.push(Warning {
        path,
        code: code.to_owned(),
    });
}

/// Reads the groups, dropping and flagging questions out of range or seen twice. Warnings of a
/// dropped thing use the index of the model's list; the rest use the place in the output.
fn read_groups(value: &Value, warnings: &mut Vec<Warning>) -> Vec<Group> {
    let mut seen: Vec<i64> = Vec::new();
    let mut groups = Vec::new();
    let listed_groups = value["groups"].as_array().cloned().unwrap_or_default();
    for (i, raw_group) in listed_groups.iter().enumerate() {
        let mut questions = Vec::new();
        let listed_questions = raw_group["questions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for (j, raw_question) in listed_questions.iter().enumerate() {
            let number = raw_question["number"].as_i64().unwrap_or(0);
            if !(1..=QUESTIONS).contains(&number) {
                warn(
                    warnings,
                    format!("groups[{i}].questions[{j}]"),
                    QUESTION_OUT_OF_RANGE,
                );
                continue;
            }
            if seen.contains(&number) {
                warn(
                    warnings,
                    format!("groups[{i}].questions[{j}]"),
                    DUPLICATE_QUESTION,
                );
                continue;
            }
            seen.push(number);
            questions.push(Question {
                number,
                prompt: text_of(&raw_question["prompt"]),
                options: raw_question["options"].clone(),
            });
        }
        groups.push(Group {
            kind: text_of(&raw_group["type"]),
            first: raw_group["first_question"].as_i64().unwrap_or(0),
            last: raw_group["last_question"].as_i64().unwrap_or(0),
            instruction: text_of(&raw_group["instruction"]),
            shared_text: raw_group["shared_text"].clone(),
            options: raw_group["options"].clone(),
            questions,
        });
    }
    groups.sort_by_key(|group| group.first);
    groups
}

/// One answer of the key, ready for a question.
struct Reading {
    raw: String,
    outcome: Result<Vec<String>, AnswerIssue>,
}

fn answers_by_number(
    value: &Value,
    known: &[i64],
    warnings: &mut Vec<Warning>,
) -> Vec<(i64, Reading)> {
    let mut found: Vec<(i64, Reading)> = Vec::new();
    for (i, answer) in value["answers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let number = answer["number"].as_i64().unwrap_or(0);
        if !known.contains(&number) {
            warn(warnings, format!("answers[{i}]"), ANSWER_WITHOUT_QUESTION);
            continue;
        }
        if found.iter().any(|(n, _)| *n == number) {
            warn(warnings, format!("answers[{i}]"), NEEDS_CHECK);
            continue;
        }
        let raw = text_of(&answer["raw"]);
        let outcome = split_variants(&raw);
        found.push((number, Reading { raw, outcome }));
    }
    found
}

fn answer_value(reading: &Reading, path: &str, warnings: &mut Vec<Warning>) -> Value {
    if reading.raw.trim().is_empty() {
        warn(warnings, path.to_owned(), NEEDS_CHECK);
        return Value::Null;
    }
    match &reading.outcome {
        Ok(variants) => {
            let marked = reading.raw.contains('/') || reading.raw.contains('(');
            if marked {
                warn(warnings, path.to_owned(), VARIANTS_TO_APPROVE);
            }
            json!({"raw": reading.raw, "variants": variants, "approve": marked})
        }
        Err(_) => {
            warn(warnings, path.to_owned(), NEEDS_CHECK);
            json!({"raw": reading.raw, "variants": [], "approve": true})
        }
    }
}

fn word_limit_value(kind: &str, instruction: &str) -> Value {
    if !LIMITED_TYPES.contains(&kind) {
        return Value::Null;
    }
    parse_word_limit(instruction).map_or(
        Value::Null,
        |(words, numbers)| json!({"words": words, "numbers": numbers}),
    )
}

/// Builds the section from the model's reading: fixes the order, flags what is odd, names the
/// missing questions and splits the answers. `with_key` says whether answer pages were given.
pub fn arrange(value: &Value, with_key: bool) -> (Value, Vec<Warning>) {
    let mut warnings = Vec::new();
    let groups = read_groups(value, &mut warnings);
    let kept: Vec<i64> = groups
        .iter()
        .flat_map(|group| group.questions.iter().map(|q| q.number))
        .collect();
    let answers = answers_by_number(value, &kept, &mut warnings);
    let reading_of = |number: i64| answers.iter().find(|(n, _)| *n == number).map(|(_, r)| r);

    let mut out_groups: Vec<Value> = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let kind = if LISTENING_GROUP_TYPES.contains(&group.kind.as_str()) {
            group.kind.as_str()
        } else {
            warn(&mut warnings, format!("groups[{index}].type"), NEEDS_CHECK);
            UNKNOWN_TYPE
        };
        if part_of(group.first) != part_of(group.last) {
            warn(&mut warnings, format!("groups[{index}]"), NEEDS_CHECK);
        }
        let mut questions: Vec<&Question> = group.questions.iter().collect();
        questions.sort_by_key(|q| q.number);
        let mut out_questions = Vec::new();
        for (j, question) in questions.iter().enumerate() {
            let path = format!("groups[{index}].questions[{j}]");
            if !(group.first..=group.last).contains(&question.number) {
                warn(&mut warnings, path.clone(), NEEDS_CHECK);
            }
            let answer = match reading_of(question.number) {
                Some(reading) => answer_value(reading, &format!("{path}.answer"), &mut warnings),
                None => {
                    if with_key {
                        warn(&mut warnings, format!("{path}.answer"), NO_ANSWER);
                    }
                    Value::Null
                }
            };
            out_questions.push(json!({
                "number": question.number,
                "part": part_of(question.number),
                "prompt": question.prompt,
                "options": question.options,
                "word_limit": word_limit_value(kind, &group.instruction),
                "answer": answer,
            }));
        }
        out_groups.push(json!({
            "position": index + 1,
            "part": part_of(group.first),
            "type": kind,
            "first_question": group.first,
            "last_question": group.last,
            "instruction": group.instruction,
            "shared_text": group.shared_text,
            "options": group.options,
            "questions": out_questions,
        }));
    }

    let answer_groups = either_order(value, &out_groups, &mut warnings);
    let missing: Vec<i64> = (1..=QUESTIONS).filter(|n| !kept.contains(n)).collect();
    for k in 0..missing.len() {
        warn(
            &mut warnings,
            format!("missing_questions[{k}]"),
            MISSING_QUESTION,
        );
    }
    let output = json!({
        "groups": out_groups,
        "answer_groups": answer_groups,
        "missing_questions": missing,
    });
    (output, warnings)
}

/// The variants of the answer of one question of the arranged groups, if it has any.
fn variants_of(groups: &[Value], number: i64) -> Option<Vec<String>> {
    let question = groups
        .iter()
        .flat_map(|g| g["questions"].as_array().into_iter().flatten())
        .find(|q| q["number"].as_i64() == Some(number))?;
    let list = question["answer"]["variants"].as_array()?;
    Some(
        list.iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
    )
}

fn has_question(groups: &[Value], number: i64) -> bool {
    groups
        .iter()
        .flat_map(|g| g["questions"].as_array().into_iter().flatten())
        .any(|q| q["number"].as_i64() == Some(number))
}

/// "IN EITHER ORDER" lists become answer groups; a list that breaks a rule is dropped.
fn either_order(value: &Value, groups: &[Value], warnings: &mut Vec<Warning>) -> Vec<Value> {
    let mut used: Vec<i64> = Vec::new();
    let mut out = Vec::new();
    for (i, list) in value["either_order"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let mut numbers: Vec<i64> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
            .collect();
        numbers.sort_unstable();
        let distinct = numbers.windows(2).all(|pair| pair[0] != pair[1]);
        let fits = (2..=MAX_EITHER_ORDER).contains(&numbers.len())
            && distinct
            && numbers
                .iter()
                .all(|n| has_question(groups, *n) && !used.contains(n));
        if !fits {
            warn(warnings, format!("either_order[{i}]"), NEEDS_CHECK);
            continue;
        }
        let mut accepted: Vec<String> = Vec::new();
        for number in &numbers {
            for variant in variants_of(groups, *number).unwrap_or_default() {
                if !accepted.contains(&variant) {
                    accepted.push(variant);
                }
            }
        }
        used.extend(&numbers);
        out.push(json!({"questions": numbers, "accepted_set": accepted, "order": "any"}));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(kind: &str, first: i64, last: i64, instruction: &str, numbers: &[i64]) -> Value {
        json!({"type": kind, "first_question": first, "last_question": last,
            "instruction": instruction, "shared_text": null, "options": null,
            "questions": numbers.iter().map(|n| json!({"number": n, "prompt": format!("Q{n}"), "options": null})).collect::<Vec<_>>()})
    }

    fn reading(groups: Vec<Value>, answers: Vec<(i64, &str)>, either: Value) -> Value {
        json!({"groups": groups,
            "answers": answers.iter().map(|(n, r)| json!({"number": n, "raw": r})).collect::<Vec<_>>(),
            "either_order": either})
    }

    fn codes(warnings: &[Warning]) -> Vec<(String, String)> {
        warnings
            .iter()
            .map(|w| (w.path.clone(), w.code.clone()))
            .collect()
    }

    fn pair(path: &str, code: &str) -> (String, String) {
        (path.to_owned(), code.to_owned())
    }

    #[test]
    fn f01_r03_word_limit_is_read_from_the_instruction() {
        let cases = [
            ("NO MORE THAN TWO WORDS AND/OR A NUMBER", Some((2, 1))),
            ("Write ONE WORD ONLY for each answer.", Some((1, 0))),
            ("NO MORE THAN THREE WORDS", Some((3, 0))),
            ("Write no more than 2 words and a number", Some((2, 1))),
            ("Choose the correct letter, A, B or C.", None),
            (
                "Write ONE WORD AND/OR A NUMBER for each answer.",
                Some((1, 1)),
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_word_limit(text), expected, "{text}");
        }
        let value = reading(
            vec![
                group("form_completion", 1, 2, "NO MORE THAN TWO WORDS", &[1, 2]),
                group("multiple_choice", 3, 4, "NO MORE THAN TWO WORDS", &[3, 4]),
            ],
            vec![],
            json!([]),
        );
        let (out, _) = arrange(&value, false);
        assert_eq!(
            out["groups"][0]["questions"][0]["word_limit"],
            json!({"words": 2, "numbers": 0})
        );
        assert_eq!(out["groups"][1]["questions"][0]["word_limit"], Value::Null);
    }

    #[test]
    fn f01_r16_a_group_type_outside_the_list_needs_check() {
        let value = reading(
            vec![
                group("form_completion", 1, 2, "", &[1, 2]),
                group("crossword", 3, 4, "NO MORE THAN TWO WORDS", &[3, 4]),
            ],
            vec![],
            json!([]),
        );
        let (out, warnings) = arrange(&value, false);
        assert_eq!(out["groups"][1]["type"], "unknown");
        assert_eq!(out["groups"][1]["questions"][0]["word_limit"], Value::Null);
        assert_eq!(out["groups"][0]["type"], "form_completion");
        assert_eq!(
            out["groups"][1]["questions"].as_array().map(Vec::len),
            Some(2)
        );
        assert!(codes(&warnings).contains(&pair("groups[1].type", NEEDS_CHECK)));
    }

    #[test]
    fn f01_r03_groups_are_sorted_and_parts_follow_the_number() {
        let value = reading(
            vec![
                group("short_answer", 11, 12, "", &[12, 11]),
                group("form_completion", 1, 2, "", &[1, 2]),
                group("note_completion", 9, 12, "", &[9]),
            ],
            vec![],
            json!([]),
        );
        let (out, warnings) = arrange(&value, false);
        let positions: Vec<i64> = out["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["first_question"].as_i64().unwrap())
            .collect();
        assert_eq!(positions, [1, 9, 11]);
        assert_eq!(out["groups"][2]["position"], 3);
        assert_eq!(out["groups"][2]["part"], 2);
        assert_eq!(out["groups"][2]["questions"][0]["number"], 11);
        assert_eq!(out["groups"][1]["questions"][0]["part"], 1);
        assert!(codes(&warnings).contains(&pair("groups[1]", NEEDS_CHECK)));
    }

    #[test]
    fn f01_r03_duplicate_and_out_of_range_questions_are_flagged() {
        let value = reading(
            vec![group("form_completion", 1, 6, "", &[5, 5, 41, 0, 6])],
            vec![],
            json!([]),
        );
        let (out, warnings) = arrange(&value, false);
        let kept: Vec<i64> = out["groups"][0]["questions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["number"].as_i64().unwrap())
            .collect();
        assert_eq!(kept, [5, 6]);
        let list = codes(&warnings);
        assert!(list.contains(&pair("groups[0].questions[1]", DUPLICATE_QUESTION)));
        assert!(list.contains(&pair("groups[0].questions[2]", QUESTION_OUT_OF_RANGE)));
        assert!(list.contains(&pair("groups[0].questions[3]", QUESTION_OUT_OF_RANGE)));
    }

    #[test]
    fn f01_r03_question_outside_its_group_range_is_flagged() {
        let value = reading(
            vec![group("form_completion", 1, 6, "", &[1, 12])],
            vec![],
            json!([]),
        );
        let (out, warnings) = arrange(&value, false);
        assert_eq!(out["groups"][0]["questions"][1]["number"], 12);
        assert!(codes(&warnings).contains(&pair("groups[0].questions[1]", NEEDS_CHECK)));
    }

    #[test]
    fn f01_r03_missing_questions_are_named_and_none_is_silent() {
        let value = reading(
            vec![group("form_completion", 1, 2, "", &[1, 2])],
            vec![],
            json!([]),
        );
        let (out, warnings) = arrange(&value, false);
        assert_eq!(out["missing_questions"].as_array().map(Vec::len), Some(38));
        assert_eq!(out["missing_questions"][0], 3);
        assert_eq!(
            warnings
                .iter()
                .filter(|w| w.code == MISSING_QUESTION)
                .count(),
            38
        );
        let (empty, warnings) = arrange(&reading(vec![], vec![], json!([])), false);
        assert_eq!(
            empty["missing_questions"].as_array().map(Vec::len),
            Some(40)
        );
        assert_eq!(warnings.len(), 40);
    }

    #[test]
    fn f01_r18_answers_are_split_and_marked_for_approval() {
        let value = reading(
            vec![group("note_completion", 1, 4, "", &[1, 2, 3, 4])],
            vec![
                (1, "(the) library"),
                (2, "Fennimore"),
                (3, "(the library"),
                (4, "  "),
                (9, "orphan"),
            ],
            json!([]),
        );
        let (out, warnings) = arrange(&value, true);
        let questions = &out["groups"][0]["questions"];
        assert_eq!(
            questions[0]["answer"],
            json!({"raw": "(the) library", "variants": ["the library", "library"], "approve": true})
        );
        assert_eq!(
            questions[1]["answer"],
            json!({"raw": "Fennimore", "variants": ["Fennimore"], "approve": false})
        );
        assert_eq!(
            questions[2]["answer"],
            json!({"raw": "(the library", "variants": [], "approve": true})
        );
        assert_eq!(questions[3]["answer"], Value::Null);
        let list = codes(&warnings);
        assert!(list.contains(&pair("groups[0].questions[0].answer", VARIANTS_TO_APPROVE)));
        assert!(!list.contains(&pair("groups[0].questions[1].answer", VARIANTS_TO_APPROVE)));
        assert!(list.contains(&pair("groups[0].questions[2].answer", NEEDS_CHECK)));
        assert!(list.contains(&pair("groups[0].questions[3].answer", NEEDS_CHECK)));
        assert!(list.contains(&pair("answers[4]", ANSWER_WITHOUT_QUESTION)));
    }

    #[test]
    fn f01_r03_a_question_without_an_answer_is_a_warning_only_when_a_key_was_given() {
        let value = reading(
            vec![group("note_completion", 1, 2, "", &[1, 2])],
            vec![(1, "a")],
            json!([]),
        );
        let (_, with_key) = arrange(&value, true);
        assert!(codes(&with_key).contains(&pair("groups[0].questions[1].answer", NO_ANSWER)));
        let (_, without) = arrange(&value, false);
        assert!(!without.iter().any(|w| w.code == NO_ANSWER));
    }

    #[test]
    fn f02_r11_either_order_pairs_become_a_group_and_broken_lists_are_dropped() {
        let value = reading(
            vec![
                group("multiple_choice_many", 19, 20, "", &[19, 20]),
                group("note_completion", 39, 40, "", &[39, 40]),
            ],
            vec![(19, "B"), (20, "E"), (39, "jobs"), (40, "jobs/work")],
            json!([
                [20, 19],
                [39, 40],
                [19, 39],
                [7, 19],
                [20],
                [1, 2, 3, 4, 5, 6, 7],
                [39, 39]
            ]),
        );
        let (out, warnings) = arrange(&value, true);
        assert_eq!(
            out["answer_groups"],
            json!([
                {"questions": [19, 20], "accepted_set": ["B", "E"], "order": "any"},
                {"questions": [39, 40], "accepted_set": ["jobs", "work"], "order": "any"},
            ])
        );
        assert_eq!(
            out["groups"][0]["questions"][0]["answer"]["variants"],
            json!(["B"])
        );
        let dropped: Vec<String> = codes(&warnings)
            .into_iter()
            .filter(|(path, code)| path.starts_with("either_order") && code == NEEDS_CHECK)
            .map(|(path, _)| path)
            .collect();
        assert_eq!(
            dropped,
            [
                "either_order[2]",
                "either_order[3]",
                "either_order[4]",
                "either_order[5]",
                "either_order[6]"
            ]
        );
    }
}
