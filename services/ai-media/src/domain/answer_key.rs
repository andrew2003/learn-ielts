//! Turning an answer as printed in the key into the answers a learner may type.
//!
//! `/` separates alternatives; text in `( )` is optional and gives a version with the text and
//! one without it. The work is bounded before it starts, so no printed text can make it grow.

/// Most accepted answers one printed answer may give.
pub const MAX_VARIANTS: usize = 20;
/// Most bracket pairs in one alternative (at most 2^4 versions of it).
pub const MAX_BRACKETS: usize = 4;
/// Longest accepted answer, in characters.
pub const MAX_VARIANT_CHARS: usize = 200;

/// Why a printed answer was not split. The text of the answer is never part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerIssue {
    Empty,
    EmptyAlternative,
    Brackets,
    TooManyBrackets,
    TooManyVariants,
    TooLong,
}

/// Cuts one alternative into its fixed pieces and its optional pieces: `a (b) c` gives fixed
/// `["a ", " c"]` and optional `["b"]`.
fn pieces(alternative: &str) -> Result<(Vec<String>, Vec<String>), AnswerIssue> {
    let mut fixed = vec![String::new()];
    let mut optional: Vec<String> = Vec::new();
    let mut inside = false;
    for c in alternative.chars() {
        match (c, inside) {
            ('(', false) => {
                inside = true;
                optional.push(String::new());
            }
            ('(', true) | (')', false) => return Err(AnswerIssue::Brackets),
            (')', true) => {
                inside = false;
                fixed.push(String::new());
            }
            (c, true) => {
                if let Some(last) = optional.last_mut() {
                    last.push(c);
                }
            }
            (c, false) => {
                if let Some(last) = fixed.last_mut() {
                    last.push(c);
                }
            }
        }
    }
    if inside {
        return Err(AnswerIssue::Brackets);
    }
    if optional.len() > MAX_BRACKETS {
        return Err(AnswerIssue::TooManyBrackets);
    }
    Ok((fixed, optional))
}

/// Every version of one alternative; the one with all the optional text comes first.
fn versions(alternative: &str) -> Result<Vec<String>, AnswerIssue> {
    let (fixed, optional) = pieces(alternative)?;
    let count = 1usize << optional.len();
    let mut found = Vec::with_capacity(count);
    for choice in 0..count {
        let mut text = fixed.first().cloned().unwrap_or_default();
        for (index, inner) in optional.iter().enumerate() {
            let keep = choice & (1 << (optional.len() - 1 - index)) == 0;
            if keep {
                text.push_str(inner);
            }
            if let Some(after) = fixed.get(index + 1) {
                text.push_str(after);
            }
        }
        found.push(text.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    Ok(found)
}

/// The answers a printed answer accepts, each once, in order of first appearance.
pub fn split_variants(raw: &str) -> Result<Vec<String>, AnswerIssue> {
    if raw.trim().is_empty() {
        return Err(AnswerIssue::Empty);
    }
    let opens = raw.chars().filter(|c| *c == '(').count();
    let closes = raw.chars().filter(|c| *c == ')').count();
    if opens != closes {
        return Err(AnswerIssue::Brackets);
    }
    let alternatives: Vec<&str> = raw.split('/').collect();
    if alternatives.len() > MAX_VARIANTS {
        return Err(AnswerIssue::TooManyVariants);
    }
    let mut variants: Vec<String> = Vec::new();
    for alternative in alternatives {
        if alternative.trim().is_empty() {
            return Err(AnswerIssue::EmptyAlternative);
        }
        for text in versions(alternative)? {
            if text.is_empty() || variants.contains(&text) {
                continue;
            }
            if text.chars().count() > MAX_VARIANT_CHARS {
                return Err(AnswerIssue::TooLong);
            }
            variants.push(text);
            if variants.len() > MAX_VARIANTS {
                return Err(AnswerIssue::TooManyVariants);
            }
        }
    }
    if variants.is_empty() {
        return Err(AnswerIssue::Empty);
    }
    Ok(variants)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(raw: &str) -> Vec<String> {
        split_variants(raw).unwrap()
    }

    #[test]
    fn f01_r18_optional_text_and_slashes_give_the_versions_with_the_text_first() {
        assert_eq!(split("(the) library"), ["the library", "library"]);
        assert_eq!(split("10 / ten"), ["10", "ten"]);
        assert_eq!(split("25(th)"), ["25th", "25"]);
        assert_eq!(
            split("(a) guide/tour guide"),
            ["a guide", "guide", "tour guide"]
        );
        assert_eq!(split("  Fennimore "), ["Fennimore"]);
        assert_eq!(split("a/a"), ["a"]);
        assert_eq!(split("(a)(b)c"), ["abc", "ac", "bc", "c"]);
    }

    #[test]
    fn f01_r18_bad_answers_are_refused_not_expanded() {
        let cases = [
            ("", AnswerIssue::Empty),
            ("   ", AnswerIssue::Empty),
            ("(the library", AnswerIssue::Brackets),
            ("a)(b", AnswerIssue::Brackets),
            ("((x))", AnswerIssue::Brackets),
            ("a//b", AnswerIssue::EmptyAlternative),
            ("a/", AnswerIssue::EmptyAlternative),
            ("(a)(b)(c)(d)(e)x", AnswerIssue::TooManyBrackets),
            ("()", AnswerIssue::Empty),
        ];
        for (raw, issue) in cases {
            assert_eq!(split_variants(raw), Err(issue), "{raw:?}");
        }
        let many = (0..25)
            .map(|n| format!("w{n}"))
            .collect::<Vec<_>>()
            .join("/");
        assert_eq!(split_variants(&many), Err(AnswerIssue::TooManyVariants));
        let long = "x".repeat(300);
        assert_eq!(split_variants(&long), Err(AnswerIssue::TooLong));
        let many_slashes = "/".repeat(100_000);
        assert_eq!(
            split_variants(&many_slashes),
            Err(AnswerIssue::TooManyVariants)
        );
        let many_brackets = "(a)".repeat(50_000);
        assert_eq!(
            split_variants(&many_brackets),
            Err(AnswerIssue::TooManyBrackets)
        );
    }

    #[test]
    fn f01_r18_the_limit_of_variants_is_exact() {
        let twenty = (0..20)
            .map(|n| format!("w{n}"))
            .collect::<Vec<_>>()
            .join("/");
        assert_eq!(split(&twenty).len(), 20);
        let four = "(a)(b)(c)(d)x/y(e)";
        assert_eq!(split(four).len(), 16 + 2);
        assert_eq!(
            split_variants(&format!("{four}/(f)(g)(h)(i)z")),
            Err(AnswerIssue::TooManyVariants)
        );
    }
}
