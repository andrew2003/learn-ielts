//! Looking a topic up by an error code or a word of its title (F08-R02). Pure: the text of the
//! learner is only compared, never used as a pattern, so `%` and `_` are plain characters.

use unicode_normalization::UnicodeNormalization;

/// Most results.
pub const MAX_RESULTS: usize = 20;
/// The longest search text, in characters.
pub const MAX_QUERY_CHARS: usize = 60;

/// Lower case, without accents (the Vietnamese d with stroke, U+0111, becomes `d`), so that
/// `dong tu` finds the accented Vietnamese title.
pub fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .flat_map(char::to_lowercase)
        .map(|c| if c == '\u{111}' { 'd' } else { c })
        .collect()
}

/// What a topic offers to be found by.
pub struct Searchable<'a> {
    pub code: &'a str,
    pub title_vi: &'a str,
    pub title_en: &'a str,
    pub error_codes: &'a [String],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matched {
    ErrorCode,
    Keyword,
}

impl Matched {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ErrorCode => "error_code",
            Self::Keyword => "keyword",
        }
    }
}

/// Indexes into `topics` that match `query` (already trimmed): the ones with an error code that
/// holds the text first, then the ones whose code or titles hold it, each in the order given.
pub fn find(topics: &[Searchable<'_>], query: &str) -> Vec<(usize, Matched)> {
    let needle = fold(query);
    if needle.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<(usize, Matched)> = Vec::new();
    for (index, topic) in topics.iter().enumerate() {
        if topic
            .error_codes
            .iter()
            .any(|code| fold(code).contains(&needle))
        {
            out.push((index, Matched::ErrorCode));
        }
    }
    for (index, topic) in topics.iter().enumerate() {
        let found = [topic.code, topic.title_vi, topic.title_en]
            .iter()
            .any(|text| fold(text).contains(&needle));
        if found && !out.iter().any(|(placed, _)| *placed == index) {
            out.push((index, Matched::Keyword));
        }
    }
    out.truncate(MAX_RESULTS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(items: &[&str]) -> Vec<String> {
        items.iter().map(|c| (*c).to_owned()).collect()
    }

    #[test]
    fn f08_r02_accents_and_case_are_folded() {
        assert_eq!(
            fold("\u{110}\u{1ed9}ng t\u{1eeb} KHUY\u{1ebe}T THI\u{1ebe}U"),
            "dong tu khuyet thieu"
        );
        assert_eq!(fold("Articles"), "articles");
    }

    #[test]
    fn f08_r02_codes_come_first_then_titles_and_wildcards_are_plain_text() {
        let own = codes(&["ART-01"]);
        let none: Vec<String> = Vec::new();
        let topics = [
            Searchable {
                code: "GR-1-01",
                title_vi: "M\u{1ea1}o t\u{1eeb} c\u{1a1} b\u{1ea3}n",
                title_en: "Basic articles",
                error_codes: &none,
            },
            Searchable {
                code: "GR-2-04",
                title_vi: "\u{110}\u{1ed9}ng t\u{1eeb}",
                title_en: "Verbs",
                error_codes: &own,
            },
        ];
        assert_eq!(
            find(&topics, "art"),
            [(1, Matched::ErrorCode), (0, Matched::Keyword)]
        );
        assert_eq!(find(&topics, "mao tu"), [(0, Matched::Keyword)]);
        assert_eq!(find(&topics, "gr-2"), [(1, Matched::Keyword)]);
        assert!(find(&topics, "%").is_empty());
        assert!(find(&topics, "_").is_empty());
        assert!(find(&topics, "\\").is_empty());
    }
}
