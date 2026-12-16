//! The owner's corrections of a transcript (F03-R05): what a request may hold and how the words
//! of a sentence follow its new text. Pure.

use common::problem::FieldError;
use serde_json::{Map, Value};

use super::pasted_text::{self, MAX_CHARS, MAX_MS};
use super::tree::{Sentence, Word};

pub const MAX_OPS: usize = 50;
pub const MAX_TEXT_CHARS: usize = 1_000;
/// A word the owner read has this confidence, so it is never doubtful again.
pub const CONFIRMED: f32 = 1.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    EditSentence {
        part: i32,
        seq: i32,
        text: String,
    },
    ConfirmSentence {
        part: i32,
        seq: i32,
    },
    /// Replaces the whole `user` transcript of a part that only has an embedded video.
    PasteTranscript {
        part: i32,
        sentences: Vec<Sentence>,
    },
    SetSentenceTime {
        part: i32,
        seq: i32,
        start_ms: i32,
        end_ms: i32,
    },
    ClearSentenceTime {
        part: i32,
        seq: i32,
    },
}

impl Op {
    pub fn part(&self) -> i32 {
        match self {
            Self::EditSentence { part, .. }
            | Self::ConfirmSentence { part, .. }
            | Self::PasteTranscript { part, .. }
            | Self::SetSentenceTime { part, .. }
            | Self::ClearSentenceTime { part, .. } => *part,
        }
    }

    /// Whether the op only makes sense for a part with an embedded video and no audio file.
    pub fn needs_embed(&self) -> bool {
        matches!(
            self,
            Self::PasteTranscript { .. }
                | Self::SetSentenceTime { .. }
                | Self::ClearSentenceTime { .. }
        )
    }
}

fn int(
    map: &Map<String, Value>,
    key: &str,
    field: &str,
    errors: &mut Vec<FieldError>,
) -> Option<i32> {
    match map.get(key) {
        None => {
            errors.push(FieldError::new(&format!("{field}.{key}"), "REQUIRED"));
            None
        }
        Some(value) => {
            let number = value.as_i64().and_then(|n| i32::try_from(n).ok());
            if number.is_none() {
                errors.push(FieldError::new(&format!("{field}.{key}"), "INVALID"));
            }
            number
        }
    }
}

/// The sentences of the `text` of a `paste_transcript` op.
fn pasted(
    object: &Map<String, Value>,
    field: &str,
    errors: &mut Vec<FieldError>,
) -> Option<Vec<Sentence>> {
    let text_field = format!("{field}.text");
    match object.get("text") {
        None => {
            errors.push(FieldError::new(&text_field, "REQUIRED"));
            None
        }
        Some(Value::String(text)) => {
            if text.len() > MAX_CHARS * 4 {
                errors.push(FieldError::new(&text_field, "TOO_LARGE"));
                return None;
            }
            match pasted_text::sentences(text) {
                Ok(sentences) => Some(sentences),
                Err(error) => {
                    errors.push(FieldError::new(&text_field, error.code()));
                    None
                }
            }
        }
        Some(_) => {
            errors.push(FieldError::new(&text_field, "INVALID"));
            None
        }
    }
}

/// Reads `{ops: [...]}`. Every problem is listed, none stops the others.
pub fn parse(map: &Map<String, Value>) -> Result<Vec<Op>, Vec<FieldError>> {
    let mut errors = Vec::new();
    let Some(Value::Array(items)) = map.get("ops") else {
        let code = if map.contains_key("ops") {
            "INVALID"
        } else {
            "REQUIRED"
        };
        return Err(vec![FieldError::new("ops", code)]);
    };
    if items.is_empty() {
        return Err(vec![FieldError::new("ops", "REQUIRED")]);
    }
    if items.len() > MAX_OPS {
        return Err(vec![FieldError::new("ops", "TOO_MANY")]);
    }
    let mut ops = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let field = format!("ops[{index}]");
        let Some(object) = item.as_object() else {
            errors.push(FieldError::new(&field, "INVALID"));
            continue;
        };
        let part = int(object, "part", &field, &mut errors);
        if part.is_some_and(|part| !(1..=4).contains(&part)) {
            errors.push(FieldError::new(&format!("{field}.part"), "OUT_OF_RANGE"));
        }
        let name = object.get("op").and_then(Value::as_str);
        let allowed: &[&str] = match name {
            Some("edit_sentence") => &["op", "part", "seq", "text"],
            Some("confirm_sentence" | "clear_sentence_time") => &["op", "part", "seq"],
            Some("paste_transcript") => &["op", "part", "text"],
            Some("set_sentence_time") => &["op", "part", "seq", "start_ms", "end_ms"],
            _ => {
                errors.push(FieldError::new(&format!("{field}.op"), "INVALID"));
                continue;
            }
        };
        for key in object.keys().filter(|key| !allowed.contains(&key.as_str())) {
            errors.push(FieldError::new(&format!("{field}.{key}"), "UNKNOWN_FIELD"));
        }
        if name == Some("paste_transcript") {
            if let (Some(part), Some(sentences)) = (part, pasted(object, &field, &mut errors)) {
                ops.push(Op::PasteTranscript { part, sentences });
            }
            continue;
        }
        let seq = int(object, "seq", &field, &mut errors);
        if seq.is_some_and(|seq| seq < 0) {
            errors.push(FieldError::new(&format!("{field}.seq"), "OUT_OF_RANGE"));
        }
        let (Some(part), Some(seq)) = (part, seq) else {
            continue;
        };
        match name {
            Some("confirm_sentence") => ops.push(Op::ConfirmSentence { part, seq }),
            Some("clear_sentence_time") => ops.push(Op::ClearSentenceTime { part, seq }),
            Some("set_sentence_time") => {
                let start = int(object, "start_ms", &field, &mut errors);
                let end = int(object, "end_ms", &field, &mut errors);
                if let (Some(start_ms), Some(end_ms)) = (start, end) {
                    let start_ok = (0..MAX_MS).contains(&i64::from(start_ms));
                    let end_ok =
                        i64::from(end_ms) > i64::from(start_ms) && i64::from(end_ms) <= MAX_MS;
                    if !start_ok {
                        errors.push(FieldError::new(
                            &format!("{field}.start_ms"),
                            "OUT_OF_RANGE",
                        ));
                    }
                    if !end_ok {
                        errors.push(FieldError::new(&format!("{field}.end_ms"), "OUT_OF_RANGE"));
                    }
                    if start_ok && end_ok {
                        ops.push(Op::SetSentenceTime {
                            part,
                            seq,
                            start_ms,
                            end_ms,
                        });
                    }
                }
            }
            _ => match object.get("text") {
                None => errors.push(FieldError::new(&format!("{field}.text"), "REQUIRED")),
                Some(Value::String(text)) => {
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    if text.is_empty() {
                        errors.push(FieldError::new(&format!("{field}.text"), "EMPTY"));
                    } else if text.chars().count() > MAX_TEXT_CHARS {
                        errors.push(FieldError::new(&format!("{field}.text"), "TOO_LONG"));
                    } else {
                        ops.push(Op::EditSentence { part, seq, text });
                    }
                }
                Some(_) => errors.push(FieldError::new(&format!("{field}.text"), "INVALID")),
            },
        }
    }
    if errors.is_empty() {
        Ok(ops)
    } else {
        Err(errors)
    }
}

/// The words of a sentence after its text became `text`. With the same number of words each
/// keeps its times; otherwise the time of the sentence is spread evenly over the new words. A
/// sentence with no times has no word times to give. Every word is confirmed.
pub fn respell(old: &[Word], start_ms: Option<i32>, end_ms: Option<i32>, text: &str) -> Vec<Word> {
    let spelled: Vec<&str> = text.split_whitespace().collect();
    if spelled.len() == old.len() {
        return spelled
            .iter()
            .zip(old)
            .map(|(text, word)| Word {
                text: (*text).to_owned(),
                start_ms: word.start_ms,
                end_ms: word.end_ms,
                confidence: Some(CONFIRMED),
            })
            .collect();
    }
    let (Some(start), Some(end)) = (start_ms, end_ms) else {
        return Vec::new();
    };
    let count = i64::try_from(spelled.len()).unwrap_or(i64::MAX).max(1);
    let span = i64::from(end) - i64::from(start);
    spelled
        .iter()
        .zip(0i64..)
        .map(|(text, index)| {
            let from = i64::from(start) + span * index / count;
            let to = i64::from(start) + span * (index + 1) / count;
            Word {
                text: (*text).to_owned(),
                start_ms: i32::try_from(from).unwrap_or(start),
                end_ms: i32::try_from(to).unwrap_or(end),
                confidence: Some(CONFIRMED),
            }
        })
        .collect()
}

/// The same words, all confirmed.
pub fn confirm(words: &[Word]) -> Vec<Word> {
    words
        .iter()
        .map(|word| Word {
            confidence: Some(CONFIRMED),
            ..word.clone()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn word(text: &str, start_ms: i32, end_ms: i32, confidence: f32) -> Word {
        Word {
            text: text.to_owned(),
            start_ms,
            end_ms,
            confidence: Some(confidence),
        }
    }

    fn read(value: Value) -> Result<Vec<Op>, Vec<(String, String)>> {
        let Value::Object(map) = value else {
            panic!("not an object")
        };
        parse(&map).map_err(|errors| errors.into_iter().map(|e| (e.field, e.code)).collect())
    }

    #[test]
    fn f03_r05_edit_keeps_or_spreads_times() {
        let old = [word("good", 100, 200, 0.5), word("mourning", 300, 500, 0.4)];
        let kept = respell(&old, Some(100), Some(500), "good morning");
        assert_eq!(
            kept.iter()
                .map(|w| (w.start_ms, w.end_ms))
                .collect::<Vec<_>>(),
            [(100, 200), (300, 500)]
        );
        assert!(kept.iter().all(|w| w.confidence == Some(1.0)));
        assert_eq!(kept[1].text, "morning");

        let spread = respell(&old, Some(0), Some(900), "a very good morning");
        assert_eq!(
            spread
                .iter()
                .map(|w| (w.start_ms, w.end_ms))
                .collect::<Vec<_>>(),
            [(0, 225), (225, 450), (450, 675), (675, 900)]
        );
        assert!(respell(&old, None, None, "one").is_empty());
    }

    #[test]
    fn f03_r05_confirm_clears_doubt_and_keeps_text() {
        let old = [word("good", 100, 200, 0.59)];
        let confirmed = confirm(&old);
        assert_eq!(confirmed[0].text, "good");
        assert_eq!(confirmed[0].confidence, Some(1.0));
    }

    #[test]
    fn f03_r05_ops_are_read_and_refused_by_field() {
        let ok = read(json!({"ops": [
            {"op": "edit_sentence", "part": 1, "seq": 0, "text": "  hello   there "},
            {"op": "confirm_sentence", "part": 2, "seq": 3}]}))
        .unwrap();
        assert_eq!(
            ok,
            [
                Op::EditSentence {
                    part: 1,
                    seq: 0,
                    text: "hello there".to_owned()
                },
                Op::ConfirmSentence { part: 2, seq: 3 }
            ]
        );
        let bad = read(json!({"ops": [
            {"op": "edit_sentence", "part": 1, "seq": 0, "text": "   "},
            {"op": "edit_sentence", "part": 1, "seq": 0, "text": "x".repeat(1001)},
            {"op": "edit_sentence", "part": 5, "seq": -1, "text": "x"},
            {"op": "confirm_sentence", "part": 1, "seq": 0, "text": "x"},
            {"op": "shout", "part": 1, "seq": 0}]}))
        .unwrap_err();
        assert_eq!(
            bad,
            [
                ("ops[0].text", "EMPTY"),
                ("ops[1].text", "TOO_LONG"),
                ("ops[2].part", "OUT_OF_RANGE"),
                ("ops[2].seq", "OUT_OF_RANGE"),
                ("ops[3].text", "UNKNOWN_FIELD"),
                ("ops[4].op", "INVALID"),
            ]
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
        );
        assert_eq!(read(json!({"ops": []})).unwrap_err()[0].1, "REQUIRED");
        let many: Vec<Value> = (0..51)
            .map(|_| json!({"op": "confirm_sentence", "part": 1, "seq": 0}))
            .collect();
        assert_eq!(read(json!({"ops": many})).unwrap_err()[0].1, "TOO_MANY");
    }
}
