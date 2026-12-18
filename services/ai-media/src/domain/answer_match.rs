//! Comparing a written answer with the accepted ones. Contractions and dotted abbreviations are
//! the same as their long forms, so `I'm` equals `I am` and `8 am` equals `8 a.m.`.
//!
//! Handled on both sides before comparing: `n't` forms (`can't` equals `cannot` and `can not`,
//! `won't` equals `will not`), `'m`, `'re`, `'ve`, `'ll`, `let's`, `'s` after `it`, `he`, `she`,
//! `that`, `there`, `here`, `what`, `who`, `where` and `how`, and abbreviations written with
//! single letters and dots (`a.m.`, `p.m.`, `e.g.`, `i.e.`). `'d` and every other `'s` stay as
//! they are because they can mean two things. Case, quote shape, white space and one final `.`,
//! `!` or `?` are ignored. Every other mark counts: `However I left` is not `However, I left`, so
//! punctuation exercises keep their key. A space before a mark does not count.

use super::exercise_hash::normalise;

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

/// The long form of one word, with the marks that followed it kept after it.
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

/// `a.m.` and `e.g.` are letters separated by dots; the dots go.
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

/// `true` when both lists hold the same answers: every answer of `given` is accepted and every
/// accepted answer is given. An empty `given` never matches.
pub fn same_answers(given: &[String], accepted: &[String]) -> bool {
    !given.is_empty()
        && !accepted.is_empty()
        && given.iter().all(|answer| matches(answer, accepted))
        && accepted.iter().all(|answer| matches(answer, given))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn f08_r02_contractions_equal_their_long_forms() {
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
    fn f08_r02_dotted_abbreviations_equal_the_plain_ones() {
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
    fn f08_r02_other_answers_and_ambiguous_forms_stay_different() {
        assert!(!matches("He is", &list(&["He was"])));
        assert!(!matches("I'd go", &list(&["I would go"])));
        assert!(!matches("John's book", &list(&["John is book"])));
        assert!(!matches("", &list(&[""])));
    }

    #[test]
    fn f08_r02_a_final_mark_is_ignored_but_commas_count() {
        assert!(matches("Yes, I am.", &list(&["yes, i am"])));
        assert!(!matches("Yes I am.", &list(&["Yes, I am."])));
        assert!(!matches("However I left", &list(&["However, I left"])));
        assert!(!matches("I left; he stayed", &list(&["I left he stayed"])));
        assert!(!matches(
            "I went home then I slept",
            &list(&["I went home. Then I slept"])
        ));
        assert!(matches("However , I left", &list(&["However, I left"])));
        assert!(same_answers(&list(&["I'm"]), &list(&["I am"])));
        assert!(!same_answers(&list(&["a"]), &list(&["a", "b"])));
        assert!(!same_answers(&[], &list(&["a"])));
    }

    #[test]
    fn f08_r02_contractions_and_abbreviations_fold_next_to_punctuation() {
        assert!(matches("Yes, I'm, sure", &list(&["Yes, I am, sure"])));
        assert!(matches("I can't, sorry", &list(&["I can not, sorry"])));
        assert!(matches("I can't. Sorry", &list(&["I cannot. Sorry"])));
        assert!(matches("At 8 a.m., we met", &list(&["At 8 am, we met"])));
        assert!(!matches("At 8 a.m. we met", &list(&["At 8 am, we met"])));
    }
}
