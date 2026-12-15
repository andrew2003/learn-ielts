//! Answers an AI proposes for a Listening draft that has none (F01-R07): the material content
//! gives to ai-media and the output it reads back. Pure. A proposal is only a proposal: it never
//! replaces an answer from the book or from a person (see `store::suggest`).

use serde_json::Value;
use uuid::Uuid;

pub const KIND: &str = "import.answer_suggest";
pub const PURPOSE: &str = "answer_suggest";
pub const SCHEMA: &str = "answer_suggest@1";
pub const SKILL: &str = "listening";
/// What the model gets of one sentence; the rest is cut.
pub const MAX_SENTENCE_CHARS: usize = 600;
pub const MAX_SENTENCES_PER_PART: usize = 400;
pub const MAX_ANSWER_CHARS: usize = 200;
pub const MAX_SENTENCES_PER_PROPOSAL: usize = 3;

/// One answer proposed for one question, as the model read it from the transcript.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub number: i32,
    pub question_hash: String,
    pub answer: String,
    pub sentence_ids: Vec<Uuid>,
}

/// The proposals of a result. An item of the wrong shape is left out; so is a second proposal for
/// the same question. Nothing here is logged.
pub fn parse_output(output: &Value) -> Vec<Proposal> {
    let mut seen = std::collections::BTreeSet::new();
    output["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let number = i32::try_from(item["number"].as_i64()?).ok()?;
            let answer = item["answer"].as_str()?.trim();
            let hash = item["question_hash"].as_str()?;
            if !(1..=40).contains(&number)
                || answer.is_empty()
                || answer.chars().count() > MAX_ANSWER_CHARS
                || hash.len() != 64
            {
                return None;
            }
            let ids: Vec<Uuid> = item["sentence_ids"]
                .as_array()?
                .iter()
                .map(|id| id.as_str().and_then(|text| Uuid::parse_str(text).ok()))
                .collect::<Option<_>>()?;
            if ids.is_empty() || ids.len() > MAX_SENTENCES_PER_PROPOSAL {
                return None;
            }
            seen.insert(number).then(|| Proposal {
                number,
                question_hash: hash.to_owned(),
                answer: answer.to_owned(),
                sentence_ids: ids,
            })
        })
        .collect()
}

/// The evidence a proposal gives a question that had none: the sentences joined, and the marks
/// from the first start to the last end when every sentence has marks.
pub fn evidence_of(
    sentences: &[(String, Option<i32>, Option<i32>)],
) -> (String, Option<(i32, i32)>) {
    let text = sentences
        .iter()
        .map(|(text, _, _)| text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let marks: Option<Vec<(i32, i32)>> = sentences
        .iter()
        .map(|(_, start, end)| Some(((*start)?, (*end)?)))
        .collect();
    let span = marks.and_then(|marks| {
        let start = marks.iter().map(|(start, _)| *start).min()?;
        let end = marks.iter().map(|(_, end)| *end).max()?;
        (start < end).then_some((start, end))
    });
    (text, span)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn f01_r07_output_items_of_the_wrong_shape_are_left_out() {
        let id = Uuid::now_v7().to_string();
        let hash = "a".repeat(64);
        let found = parse_output(&json!({"questions": [
            {"number": 3, "question_hash": hash, "answer": " library ", "sentence_ids": [id], "confidence": 0.9},
            {"number": 3, "question_hash": hash, "answer": "again", "sentence_ids": [id]},
            {"number": 4, "question_hash": "short", "answer": "x", "sentence_ids": [id]},
            {"number": 5, "question_hash": hash, "answer": "", "sentence_ids": [id]},
            {"number": 6, "question_hash": hash, "answer": "x", "sentence_ids": []},
            {"number": 7, "question_hash": hash, "answer": "x", "sentence_ids": ["nope"]},
            {"number": 41, "question_hash": hash, "answer": "x", "sentence_ids": [id]},
        ]}));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].answer, "library");
        assert!(parse_output(&json!({})).is_empty());
    }

    #[test]
    fn f01_r07_evidence_marks_cover_every_sentence_or_none() {
        let both = [
            ("One.".to_owned(), Some(100), Some(200)),
            ("Two.".to_owned(), Some(300), Some(450)),
        ];
        assert_eq!(
            evidence_of(&both),
            ("One. Two.".to_owned(), Some((100, 450)))
        );
        let partial = [
            ("One.".to_owned(), Some(100), Some(200)),
            ("Two.".to_owned(), None, None),
        ];
        assert_eq!(evidence_of(&partial).1, None);
    }
}
