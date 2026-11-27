//! How two answers are made comparable. Case and surrounding spaces never matter; punctuation
//! inside the answer does (`ice-cream` is not `ice cream`).

use super::{numbers, spelling_pairs};

/// Curly quotes and apostrophes become the plain ones.
fn straight(c: char) -> char {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{201B}' | '\u{2032}' | '\u{00B4}' | '`' => '\'',
        '\u{201C}' | '\u{201D}' | '\u{201F}' | '\u{2033}' => '"',
        other => other,
    }
}

/// A word, or each hyphenated part of it, in its canonical spelling.
fn spelled(token: &str) -> String {
    if let Some(canonical) = spelling_pairs::canonical(token) {
        return canonical.to_owned();
    }
    if token.contains('-') {
        return token
            .split('-')
            .map(|part| spelling_pairs::canonical(part).unwrap_or(part))
            .collect::<Vec<_>>()
            .join("-");
    }
    token.to_owned()
}

/// The comparable form of an answer: quotes straightened, lower case, every run of white space
/// (tab and no-break space included) one space, no space at either end, number words as digits,
/// spelling variants in one form. Applying it twice gives the same text.
pub fn normalize(text: &str) -> String {
    let lowered: String = text
        .chars()
        .map(straight)
        .collect::<String>()
        .to_lowercase();
    let tokens: Vec<&str> = lowered.split_whitespace().collect();
    numbers::digits(&tokens)
        .iter()
        .map(|token| spelled(token))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_and_spaces_do_not_matter() {
        assert_eq!(normalize("Library "), "library");
        assert_eq!(normalize("  the   library"), "the library");
        assert_eq!(normalize("The\tLibrary\u{00A0}"), "the library");
        assert_eq!(normalize("   "), "");
        assert_eq!(normalize(""), "");
    }

    #[test]
    fn punctuation_inside_the_answer_matters() {
        assert_ne!(normalize("ice-cream"), normalize("ice cream"));
        assert_eq!(normalize("O\u{2019}Brien"), normalize("o'brien"));
    }

    #[test]
    fn numbers_and_spellings_are_one_form() {
        assert_eq!(normalize("Two"), "2");
        assert_eq!(normalize("Twenty-One"), "21");
        assert_eq!(normalize("twenty one"), "21");
        assert_eq!(normalize("Color"), "colour");
        assert_eq!(
            normalize("the color-coded centre"),
            "the colour-coded centre"
        );
    }

    #[test]
    fn f02_r15_normalize_is_idempotent() {
        for text in [
            "Library ",
            "  the   library",
            "TWENTY-ONE",
            "twenty one",
            "one hundred",
            "Color Center",
            "O\u{2019}Brien\u{00A0}Hall",
            "ice-cream",
            "İstanbul",
            "ΣΊΣΥΦΟΣ",
            "21 June",
            "two-thirds",
            "",
            "   ",
            "whilst traveling towards the theater",
        ] {
            let once = normalize(text);
            assert_eq!(normalize(&once), once, "{text:?}");
        }
    }
}
