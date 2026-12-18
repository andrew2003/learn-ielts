//! Grading of an exercise with fixed answers, by rule. Pure: no database, no clock.
//!
//! `canonical` and `matches` are a copy of the rule in `ai-media`
//! (`services/ai-media/src/domain/answer_match.rs`): a service never imports another service's
//! code, so the same vectors pin both copies and a change goes to both. Contractions and dotted
//! abbreviations are the same as their long forms; case, white space, quote shape and one final
//! `.`, `!` or `?` are ignored; commas and every other mark count; `'d` and a possessive `'s`
//! are not expanded.

use serde_json::Value;

use super::ExerciseKind;
use super::exercise_hash::normalise;

/// Longest text answer of a graded exercise, in characters.
pub const MAX_TEXT_CHARS: usize = 1000;
/// Most pieces of a `reorder` answer.
pub const MAX_PIECES: usize = 30;
/// Longest piece, in characters.
pub const MAX_PIECE_CHARS: usize = 200;
/// Longest own sentence, in characters (what `ai-media` accepts).
pub const MAX_SENTENCE_CHARS: usize = 500;

const FORMS: [(&str, &str); 20] = [
    ("isn't", "is not"),
    ("aren't", "are not"),
    ("wasn't", "was not"),
    ("weren't", "were not"),
    ("don't", "do not"),
    ("doesn't", "does not"),
    ("didn't", "did not"),
    ("haven't", "have not"),
    ("hasn't", "has not"),
    ("hadn't", "had not"),
    ("won't", "will not"),
    ("wouldn't", "would not"),
    ("shouldn't", "should not"),
    ("couldn't", "could not"),
    ("mustn't", "must not"),
    ("needn't", "need not"),
    ("shan't", "shall not"),
    ("can't", "cannot"),
    ("let's", "let us"),
    ("i'm", "i am"),
];

const IS_BASES: [&str; 10] = [
    "it", "he", "she", "that", "there", "here", "what", "who", "where", "how",
];

fn is_mark(c: char) -> bool {
    matches!(c, ',' | ';' | ':' | '.' | '!' | '?')
}

fn expand_token(token: &str) -> String {
    let core = token.trim_end_matches(is_mark);
    let tail = &token[core.len()..];
    match dotted_abbreviation(core) {
        Some(short) => format!("{short}{}", tail.strip_prefix('.').unwrap_or(tail)),
        None => format!("{}{tail}", expand_word(core)),
    }
}

fn expand_word(token: &str) -> String {
    for (short, long) in FORMS.iter() {
        if token == *short {
            return (*long).to_owned();
        }
    }
    if let Some(base) = token.strip_suffix("'s")
        && IS_BASES.contains(&base)
    {
        return format!("{base} is");
    }
    for (suffix, long) in [
        ("'re", "are"),
        ("'ve", "have"),
        ("'ll", "will"),
        ("'m", "am"),
    ] {
        if let Some(base) = token.strip_suffix(suffix)
            && !base.is_empty()
        {
            return format!("{base} {long}");
        }
    }
    token.to_owned()
}

fn dotted_abbreviation(token: &str) -> Option<String> {
    let stripped = token.strip_suffix('.').unwrap_or(token);
    let parts: Vec<&str> = stripped.split('.').collect();
    let single = |part: &&str| part.chars().count() == 1 && part.chars().all(char::is_alphabetic);
    (parts.len() >= 2 && parts.iter().all(single)).then(|| parts.concat())
}

/// The form two answers are compared in.
pub fn canonical(text: &str) -> String {
    let base = normalise(text);
    let expanded: Vec<String> = base.split_whitespace().map(expand_token).collect();
    let words: Vec<String> = expanded
        .iter()
        .flat_map(|part| part.split_whitespace().map(str::to_owned))
        .collect();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    for word in words {
        let marks_only = word.chars().all(is_mark);
        let after_can = word
            .strip_prefix("not")
            .filter(|rest| rest.chars().all(is_mark));
        match (out.last_mut(), after_can) {
            (Some(last), _) if marks_only => last.push_str(&word),
            (Some(last), Some(rest)) if last == "can" => *last = format!("cannot{rest}"),
            _ => out.push(word),
        }
    }
    out.join(" ")
}

/// `true` when `given` is one of the `accepted` answers.
pub fn matches(given: &str, accepted: &[String]) -> bool {
    let wanted = canonical(given);
    !wanted.is_empty() && accepted.iter().any(|answer| canonical(answer) == wanted)
}

/// What the learner sent, once its shape is checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Given {
    Text(String),
    Pieces(Vec<String>),
}

/// Why a value is refused: the code of the field error on `value`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueError {
    Invalid,
    Empty,
    TooLong,
}

impl ValueError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Invalid => "INVALID",
            Self::Empty => "EMPTY",
            Self::TooLong => "TOO_LONG",
        }
    }
}

/// Checks the shape of `value` for an exercise of this kind. Only `reorder` takes an array.
pub fn read_value(kind: ExerciseKind, value: &Value) -> Result<Given, ValueError> {
    let max_text = if kind == ExerciseKind::OwnSentence {
        MAX_SENTENCE_CHARS
    } else {
        MAX_TEXT_CHARS
    };
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Err(ValueError::Empty);
            }
            if trimmed.chars().count() > max_text {
                return Err(ValueError::TooLong);
            }
            if kind == ExerciseKind::OwnSentence {
                Ok(Given::Text(trimmed.to_owned()))
            } else {
                Ok(Given::Text(text.clone()))
            }
        }
        Value::Array(items) if kind == ExerciseKind::Reorder => {
            if items.is_empty() {
                return Err(ValueError::Empty);
            }
            if items.len() > MAX_PIECES {
                return Err(ValueError::TooLong);
            }
            let mut pieces = Vec::with_capacity(items.len());
            for item in items {
                let Value::String(piece) = item else {
                    return Err(ValueError::Invalid);
                };
                if piece.chars().count() > MAX_PIECE_CHARS {
                    return Err(ValueError::TooLong);
                }
                pieces.push(piece.clone());
            }
            Ok(Given::Pieces(pieces))
        }
        _ => Err(ValueError::Invalid),
    }
}

/// The same pieces, whatever their order.
fn same_pieces(given: &[String], pieces: &[String]) -> bool {
    let mut left: Vec<&str> = given.iter().map(|piece| piece.trim()).collect();
    let mut right: Vec<&str> = pieces.iter().map(|piece| piece.trim()).collect();
    left.sort_unstable();
    right.sort_unstable();
    left == right
}

/// Whether the answer is right. `pieces` are the exercise's own pieces (for `reorder`).
pub fn is_correct(given: &Given, pieces: &[String], accepted: &[String]) -> bool {
    match given {
        Given::Text(text) => matches(text, accepted),
        Given::Pieces(items) => {
            if !same_pieces(items, pieces) {
                return false;
            }
            let joined: Vec<&str> = items.iter().map(|piece| piece.trim()).collect();
            matches(&joined.join(" "), accepted)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    // The next five tests carry the cases of `services/ai-media/src/domain/answer_match.rs`.

    #[test]
    fn f08_r08_contractions_equal_their_long_forms() {
        for (a, b) in [
            ("I'm", "I am"),
            ("I\u{2019}m", "I am"),
            ("isn't", "is not"),
            ("don't", "do not"),
            ("can't", "cannot"),
            ("can't", "can not"),
            ("it's", "it is"),
            ("They're", "they are"),
            ("we've", "we have"),
            ("she'll", "she will"),
            ("Won't", "will not"),
        ] {
            assert!(matches(a, &list(&[b])), "{a} / {b}");
            assert!(matches(b, &list(&[a])), "{b} / {a}");
        }
    }

    #[test]
    fn f08_r08_dotted_abbreviations_equal_the_plain_ones() {
        assert!(matches("8 am", &list(&["8 a.m."])));
        assert!(matches("8 a.m.", &list(&["8 am"])));
        assert!(matches("8 a.m", &list(&["8 a.m."])));
        assert!(matches("eg", &list(&["e.g."])));
        assert!(matches(
            "He left at 5 p.m. today.",
            &list(&["he left at 5 pm today"])
        ));
    }

    #[test]
    fn f08_r08_other_answers_and_ambiguous_forms_stay_different() {
        assert!(!matches("He is", &list(&["He was"])));
        assert!(!matches("I'd go", &list(&["I would go"])));
        assert!(!matches("John's book", &list(&["John is book"])));
        assert!(!matches("", &list(&[""])));
    }

    #[test]
    fn f08_r08_a_final_mark_is_ignored_but_commas_count() {
        assert!(matches("Yes, I am.", &list(&["yes, i am"])));
        assert!(!matches("Yes I am.", &list(&["Yes, I am."])));
        assert!(!matches("However I left", &list(&["However, I left"])));
        assert!(!matches("I left; he stayed", &list(&["I left he stayed"])));
        assert!(!matches(
            "I went home then I slept",
            &list(&["I went home. Then I slept"])
        ));
        assert!(matches("However , I left", &list(&["However, I left"])));
    }

    #[test]
    fn f08_r08_contractions_and_abbreviations_fold_next_to_punctuation() {
        assert!(matches("Yes, I'm, sure", &list(&["Yes, I am, sure"])));
        assert!(matches("I can't, sorry", &list(&["I can not, sorry"])));
        assert!(matches("I can't. Sorry", &list(&["I cannot. Sorry"])));
        assert!(matches("At 8 a.m., we met", &list(&["At 8 am, we met"])));
        assert!(!matches("At 8 a.m. we met", &list(&["At 8 am, we met"])));
    }

    #[test]
    fn f08_r08_values_have_the_shape_of_the_kind() {
        let text = |value: Value, kind| read_value(kind, &value);
        assert_eq!(
            text(json!("an"), ExerciseKind::ChooseAnswer),
            Ok(Given::Text("an".to_owned()))
        );
        assert_eq!(
            text(json!(["a"]), ExerciseKind::FillBlank),
            Err(ValueError::Invalid)
        );
        assert_eq!(
            text(json!(""), ExerciseKind::FillBlank),
            Err(ValueError::Empty)
        );
        assert_eq!(
            text(json!("   "), ExerciseKind::Rewrite),
            Err(ValueError::Empty)
        );
        assert_eq!(
            text(json!("x".repeat(1001)), ExerciseKind::Rewrite),
            Err(ValueError::TooLong)
        );
        assert!(text(json!("x".repeat(1000)), ExerciseKind::Rewrite).is_ok());
        assert_eq!(
            text(json!(vec!["p"; 31]), ExerciseKind::Reorder),
            Err(ValueError::TooLong)
        );
        assert_eq!(
            text(json!(["x".repeat(201)]), ExerciseKind::Reorder),
            Err(ValueError::TooLong)
        );
        assert_eq!(
            text(json!([1]), ExerciseKind::Reorder),
            Err(ValueError::Invalid)
        );
        assert_eq!(
            text(json!([]), ExerciseKind::Reorder),
            Err(ValueError::Empty)
        );
        assert_eq!(
            text(json!(" I wrote. "), ExerciseKind::OwnSentence),
            Ok(Given::Text("I wrote.".to_owned()))
        );
        assert_eq!(
            text(json!("x".repeat(501)), ExerciseKind::OwnSentence),
            Err(ValueError::TooLong)
        );
        assert_eq!(
            text(json!(["a"]), ExerciseKind::OwnSentence),
            Err(ValueError::Invalid)
        );
    }

    #[test]
    fn f08_r08_reorder_needs_exactly_the_pieces() {
        let pieces = list(&["is", "in this river", "the water", "cold"]);
        let accepted = list(&["The water in this river is cold."]);
        let right = Given::Pieces(list(&["the water", "in this river", "is", "cold"]));
        assert!(is_correct(&right, &pieces, &accepted));
        let missing = Given::Pieces(list(&["the water", "in this river", "is"]));
        assert!(!is_correct(&missing, &pieces, &accepted));
        let repeated = Given::Pieces(list(&["the water", "the water", "is", "cold"]));
        assert!(!is_correct(&repeated, &pieces, &accepted));
        let foreign = Given::Pieces(list(&["the water", "in this river", "is", "hot"]));
        assert!(!is_correct(&foreign, &pieces, &accepted));
        let joined = Given::Text("The water in this river is cold".to_owned());
        assert!(is_correct(&joined, &pieces, &accepted));
        let wrong_order = Given::Pieces(list(&["is", "the water", "in this river", "cold"]));
        assert!(!is_correct(&wrong_order, &pieces, &accepted));
    }
}
