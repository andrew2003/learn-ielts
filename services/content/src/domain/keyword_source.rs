//! What `learning` may see of the transcript of one part to pick words from (F03-R23): the
//! sentences that hold the answers, with every word of an accepted answer taken out, so that no
//! key leaves this service (F03-R18). Pure.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use uuid::Uuid;

use super::answers::Source;
use super::hints::SOURCE_ORDER;
use super::transcript::{build, sentence_id};
use super::tree::{SectionContent, TranscriptSource};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeywordSentence {
    pub id: Uuid,
    pub text: String,
}

struct Line {
    id: Uuid,
    text: String,
    holds_answer: bool,
}

/// A word or a number of `text`, in lower case and without the commas of a number.
struct Token {
    place: Range<usize>,
    word: String,
}

/// Runs of letters and digits. A comma between two digits does not split a number.
fn tokens(text: &str) -> Vec<Token> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let digit = |index: usize| chars.get(index).is_some_and(|(_, c)| c.is_ascii_digit());
    let mut found = Vec::new();
    let mut start: Option<usize> = None;
    let mut word = String::new();
    for (index, (offset, c)) in chars.iter().enumerate() {
        if c.is_alphanumeric() {
            start.get_or_insert(*offset);
            word.extend(c.to_lowercase());
        } else if !(*c == ',' && index > 0 && digit(index - 1) && digit(index + 1))
            && let Some(from) = start.take()
        {
            found.push(Token {
                place: from..*offset,
                word: std::mem::take(&mut word),
            });
        }
    }
    if let Some(from) = start {
        found.push(Token {
            place: from..text.len(),
            word,
        });
    }
    found
}

/// The word itself and, in a word such as `AB12`, its letters and its digits.
fn pieces(word: &str) -> impl Iterator<Item = &str> {
    std::iter::once(word)
        .chain(word.split(|c: char| !c.is_alphabetic()))
        .chain(word.split(|c: char| !c.is_numeric()))
        .filter(|piece| !piece.is_empty())
}

/// Whether `word` is an answer word, or differs from one only by a plural ending.
fn gives_away(word: &str, answers: &BTreeSet<String>) -> bool {
    let has = |candidate: &str| !candidate.is_empty() && answers.contains(candidate);
    if has(word) || has(&format!("{word}s")) || has(&format!("{word}es")) {
        return true;
    }
    if word.strip_suffix('s').is_some_and(has) || word.strip_suffix("es").is_some_and(has) {
        return true;
    }
    let from_plural = word
        .strip_suffix("ies")
        .is_some_and(|stem| has(&format!("{stem}y")));
    let to_plural = word
        .strip_suffix('y')
        .is_some_and(|stem| has(&format!("{stem}ies")));
    from_plural || to_plural
}

/// The tokens that spell an answer one letter or digit at a time (`H, U, N, T`).
fn spelled(found: &[Token], answers: &BTreeSet<String>) -> BTreeSet<usize> {
    let mut hidden = BTreeSet::new();
    let single = |token: &Token| token.word.chars().count() == 1;
    let mut start = 0;
    while start < found.len() {
        let run = found[start..].iter().take_while(|t| single(t)).count();
        if run >= 2 {
            let letters: Vec<char> = found[start..start + run]
                .iter()
                .flat_map(|token| token.word.chars().next())
                .collect();
            let joined: String = letters.iter().collect();
            for answer in answers.iter().filter(|answer| answer.chars().count() >= 2) {
                for (byte, _) in joined.match_indices(answer.as_str()) {
                    let from = start + joined[..byte].chars().count();
                    hidden.extend(from..from + answer.chars().count());
                }
            }
        }
        start += run.max(1);
    }
    hidden
}

fn without(text: &str, answers: &BTreeSet<String>) -> String {
    let found = tokens(text);
    let letters = spelled(&found, answers);
    let mut kept = String::with_capacity(text.len());
    let mut from = 0;
    for (index, token) in found.iter().enumerate() {
        if letters.contains(&index) || pieces(&token.word).any(|piece| gives_away(piece, answers)) {
            kept.push_str(&text[from..token.place.start]);
            from = token.place.end;
        }
    }
    kept.push_str(&text[from..]);
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every word of every accepted answer of `part` that `user_id` can be graded against.
fn answer_words(content: &SectionContent, part: i32, user_id: Uuid) -> BTreeSet<String> {
    let questions = || {
        content
            .groups
            .iter()
            .filter(|group| group.part == part)
            .flat_map(|group| &group.questions)
    };
    let numbers: BTreeSet<i32> = questions().map(|question| question.number).collect();
    let own = questions()
        .flat_map(|question| &question.answers)
        .filter(|answer| answer.source != Source::User || answer.created_by == Some(user_id))
        .flat_map(|answer| &answer.accepted);
    let grouped = content
        .answer_groups
        .iter()
        .filter(|group| group.questions.iter().any(|n| numbers.contains(n)))
        .flat_map(|group| &group.accepted_set);
    own.chain(grouped)
        .flat_map(|text| tokens(text))
        .flat_map(|token| pieces(&token.word).map(str::to_owned).collect::<Vec<_>>())
        .collect()
}

/// The sentences the learner is shown in the transcript; for a part with no time marks (a lesson
/// written by AI), every sentence of the first source that has one.
fn lines(
    content: &SectionContent,
    transcript_ids: &BTreeMap<(i32, TranscriptSource), Uuid>,
    part: i32,
) -> Vec<Line> {
    let marked: Vec<Line> = build(content, transcript_ids)
        .into_iter()
        .filter(|sentence| sentence.part == part)
        .map(|sentence| Line {
            id: sentence.id,
            holds_answer: !sentence.question_numbers.is_empty(),
            text: sentence.text,
        })
        .collect();
    if !marked.is_empty() {
        return marked;
    }
    let evidence: BTreeSet<i32> = content
        .groups
        .iter()
        .filter(|group| group.part == part)
        .flat_map(|group| &group.questions)
        .filter_map(|question| question.evidence.as_ref())
        .flat_map(|evidence| evidence.sentence_seqs.iter().copied())
        .collect();
    SOURCE_ORDER
        .iter()
        .find_map(|source| {
            let transcript = content.transcripts.iter().find(|found| {
                found.part == part && found.source == *source && !found.sentences.is_empty()
            })?;
            let id = *transcript_ids.get(&(part, *source))?;
            Some(
                (1..)
                    .zip(&transcript.sentences)
                    .map(|(seq, sentence)| Line {
                        id: sentence_id(id, seq),
                        text: sentence.text.clone(),
                        holds_answer: evidence.contains(&seq),
                    })
                    .collect(),
            )
        })
        .unwrap_or_default()
}

/// The sentences of `part` that hold an answer (all of them when none is marked), without the
/// words of any answer.
pub fn keyword_sentences(
    content: &SectionContent,
    transcript_ids: &BTreeMap<(i32, TranscriptSource), Uuid>,
    part: i32,
    user_id: Uuid,
) -> Vec<KeywordSentence> {
    let mut found = lines(content, transcript_ids, part);
    if found.iter().any(|line| line.holds_answer) {
        found.retain(|line| line.holds_answer);
    }
    let answers = answer_words(content, part, user_id);
    found
        .into_iter()
        .map(|line| KeywordSentence {
            id: line.id,
            text: without(&line.text, &answers),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(words: &[&str]) -> BTreeSet<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn f03_r18_answer_words_and_their_plurals_are_taken_out() {
        let cases: [(&str, &[&str], &str); 8] = [
            ("The Library opens.", &["library"], "The opens."),
            ("Two libraries.", &["library"], "Two ."),
            ("One box, two boxes.", &["box"], "One , two ."),
            ("A bus stop.", &["buses"], "A stop."),
            ("Pay 1,500 pounds.", &["1500"], "Pay pounds."),
            ("Flat AB12, please.", &["ab"], "Flat , please."),
            (
                "Librarian at the desk.",
                &["library"],
                "Librarian at the desk.",
            ),
            ("Café BÉTON is open.", &["béton"], "Café is open."),
        ];
        for (text, answers, expected) in cases {
            assert_eq!(without(text, &set(answers)), expected, "{text}");
        }
    }

    #[test]
    fn f03_r18_an_answer_spelled_letter_by_letter_is_taken_out() {
        let answers = set(&["hunt", "42"]);
        assert_eq!(
            without("It is H, U, N, T. Yes", &answers),
            "It is , , , . Yes"
        );
        assert_eq!(without("Call 4 2 now", &answers), "Call now");
        assert_eq!(without("H-U-N-T-E-R", &answers), "----E-R");
        assert_eq!(without("I a m here", &answers), "I a m here");
    }
}
