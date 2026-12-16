//! One line of a kaikki.org export of the English or the Vietnamese Wiktionary (JSON lines).

use serde::Deserialize;

use super::{
    Entry, Line, Link, LinkKind, MAX_WORD_CHARS, Sense, Source, cut, part_of_speech, sense_id,
};
use crate::vocab::headword_key;

const MAX_SENSES: usize = 30;
const MAX_EXAMPLES: usize = 3;
const MAX_FAMILY_WORDS: usize = 20;
const MAX_IPA_CHARS: usize = 200;
/// Tags of a pronunciation, lower case. The Vietnamese edition writes its own names.
const UK_TAGS: [&str; 7] = [
    "uk",
    "british",
    "received-pronunciation",
    "england",
    "southern-england",
    "standard-southern-british",
    "anh",
];
const US_TAGS: [&str; 6] = [
    "us",
    "american",
    "general-american",
    "ga",
    "m\u{1ef9}",
    "hoa k\u{1ef3}",
];
/// A word with its own name for something: "Initialism of ..." is a meaning, not a spelling.
const OWN_MEANING_TAGS: [&str; 3] = ["abbreviation", "initialism", "acronym"];
/// A spelling nobody writes today leads nowhere.
const DEAD_TAGS: [&str; 2] = ["obsolete", "archaic"];
/// A spelling of how a word is said, or of a dialect: often a common word itself ("an" for
/// "and"), which must keep its own meanings.
const COLLOQUIAL_TAGS: [&str; 4] = [
    "pronunciation-spelling",
    "eye-dialect",
    "dialectal",
    "nonstandard",
];

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawLine {
    word: Option<String>,
    pos: Option<String>,
    lang_code: Option<String>,
    redirect: Option<String>,
    senses: Vec<RawSense>,
    translations: Vec<Translation>,
    sounds: Vec<Sound>,
    derived: Vec<Target>,
    related: Vec<Target>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawSense {
    glosses: Vec<String>,
    tags: Vec<String>,
    form_of: Vec<Target>,
    alt_of: Vec<Target>,
    examples: Vec<Example>,
    translations: Vec<Translation>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Translation {
    code: Option<String>,
    lang_code: Option<String>,
    word: Option<String>,
    sense: Option<String>,
}

impl Translation {
    fn vietnamese(&self) -> Option<&str> {
        let is_vietnamese = [&self.code, &self.lang_code]
            .into_iter()
            .any(|code| code.as_deref() == Some("vi"));
        self.word
            .as_deref()
            .map(str::trim)
            .filter(|word| is_vietnamese && !word.is_empty())
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Sound {
    ipa: Option<String>,
    tags: Vec<String>,
    raw_tags: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Target {
    word: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Example {
    text: Option<String>,
    r#type: Option<String>,
}

/// The entry and the links of one line. A line that is broken or has a wrong type anywhere is
/// skipped.
pub fn parse_line(source: Source, line: &str) -> Line {
    let line = line.trim();
    if line.is_empty() {
        return Line::Ignored;
    }
    if !line.starts_with('{') {
        return Line::Skipped;
    }
    let Ok(raw) = serde_json::from_str::<RawLine>(line) else {
        return Line::Skipped;
    };
    if raw.redirect.is_some() || raw.lang_code.as_deref().is_some_and(|code| code != "en") {
        return Line::Ignored;
    }
    let Some(word) = raw.word.as_deref().map(str::trim) else {
        return Line::Skipped;
    };
    if raw.lang_code.is_none() {
        return Line::Ignored;
    }
    if word.is_empty() || word.chars().count() > MAX_WORD_CHARS {
        return Line::Skipped;
    }
    let Some(pos) = part_of_speech(raw.pos.as_deref().unwrap_or_default()) else {
        return Line::Ignored;
    };

    let key = headword_key(word);
    let (senses, links) = senses_and_links(source, &key, pos, &raw);
    let mut entries = Vec::new();
    if !senses.is_empty() {
        let (ipa_uk, ipa_us) = sounds(&raw.sounds);
        entries.push(Entry {
            ipa_uk,
            ipa_us,
            word_family: family(&key, &raw),
            senses,
            ..Entry::bare(word, pos)
        });
    }
    Line::Found { entries, links }
}

fn has_tag(sense: &RawSense, tags: &[&str]) -> bool {
    sense.tags.iter().any(|tag| tags.contains(&tag.as_str()))
}

/// The meanings of a line, and where its forms and spellings lead. A sense that only says
/// "form of" or "spelling of" is a link; a misspelling is nothing at all, so that it is never
/// silently corrected.
fn senses_and_links(
    source: Source,
    key: &str,
    pos: &str,
    raw: &RawLine,
) -> (Vec<Sense>, Vec<Link>) {
    let mut senses: Vec<Sense> = Vec::new();
    let mut links: Vec<Link> = Vec::new();
    let mut used_vietnamese: Vec<&str> = Vec::new();
    for sense in &raw.senses {
        if has_tag(sense, &["misspelling"]) {
            continue;
        }
        let (kind, targets): (LinkKind, &[Target]) = if !sense.form_of.is_empty() {
            (LinkKind::Form, &sense.form_of)
        } else if has_tag(sense, &OWN_MEANING_TAGS) {
            (LinkKind::Alt, &[])
        } else {
            (LinkKind::Alt, &sense.alt_of)
        };
        if !targets.is_empty() {
            let colloquial = kind == LinkKind::Alt && has_tag(sense, &COLLOQUIAL_TAGS);
            if !has_tag(sense, &DEAD_TAGS) && !colloquial {
                for to_key in targets
                    .iter()
                    .filter_map(|target| target.word.as_deref())
                    .map(headword_key)
                {
                    let link = Link {
                        from_key: key.to_owned(),
                        to_key,
                        kind,
                    };
                    let usable = !link.to_key.is_empty()
                        && link.to_key.chars().count() <= MAX_WORD_CHARS
                        && link.to_key != key;
                    if usable && !links.contains(&link) {
                        links.push(link);
                    }
                }
            }
            continue;
        }

        let gloss = sense
            .glosses
            .last()
            .map(|gloss| gloss.trim())
            .filter(|gloss| !gloss.is_empty());
        let (meaning_en, meaning_vi) = if source == Source::ViWiktionary {
            (None, gloss.map(cut))
        } else {
            let mut words: Vec<&str> = Vec::new();
            for word in sense
                .translations
                .iter()
                .filter_map(Translation::vietnamese)
            {
                if !words.contains(&word) {
                    words.push(word);
                }
            }
            used_vietnamese.extend(&words);
            let joined = (!words.is_empty()).then(|| cut(&words.join(", ")));
            (gloss.map(cut), joined)
        };
        let Some(text) = meaning_en.as_deref().or(meaning_vi.as_deref()) else {
            continue;
        };
        senses.push(Sense {
            id: sense_id(source, key, pos, text),
            examples: examples(&sense.examples),
            meaning_en,
            meaning_vi,
        });
    }
    if source == Source::EnWiktionary {
        for meaning_vi in word_level(&raw.translations, &used_vietnamese) {
            senses.push(Sense {
                id: sense_id(source, key, pos, &meaning_vi),
                meaning_en: None,
                meaning_vi: Some(meaning_vi),
                examples: Vec::new(),
            });
        }
    }
    senses.truncate(MAX_SENSES);
    (senses, links)
}

/// The translations given for the word as a whole, one line for each meaning they name.
fn word_level(translations: &[Translation], used: &[&str]) -> Vec<String> {
    let mut groups: Vec<(Option<&str>, Vec<&str>)> = Vec::new();
    for translation in translations {
        let Some(word) = translation.vietnamese() else {
            continue;
        };
        if used.contains(&word) {
            continue;
        }
        let sense = translation.sense.as_deref();
        match groups.iter_mut().find(|(name, _)| *name == sense) {
            Some((_, words)) if !words.contains(&word) => words.push(word),
            Some(_) => {}
            None => groups.push((sense, vec![word])),
        }
    }
    groups
        .into_iter()
        .map(|(_, words)| cut(&words.join(", ")))
        .collect()
}

/// Sentences of use first, quotations after them.
fn examples(examples: &[Example]) -> Vec<String> {
    let mut ordered: Vec<&Example> = examples.iter().collect();
    ordered.sort_by_key(|example| example.r#type.as_deref() != Some("example"));
    ordered
        .into_iter()
        .filter_map(|example| example.text.as_deref())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .take(MAX_EXAMPLES)
        .map(cut)
        .collect()
}

/// The British and the American pronunciation. One that names no variety is left out: it would
/// be shown as something the source does not say.
fn sounds(sounds: &[Sound]) -> (Option<String>, Option<String>) {
    let first = |variety: &[&str]| {
        sounds
            .iter()
            .filter(|sound| {
                sound
                    .tags
                    .iter()
                    .chain(&sound.raw_tags)
                    .any(|tag| variety.contains(&tag.to_lowercase().as_str()))
            })
            .filter_map(|sound| sound.ipa.as_deref())
            .map(|ipa| {
                ipa.trim()
                    .trim_start_matches(['/', '['])
                    .trim_end_matches(['/', ']'])
            })
            .find(|ipa| !ipa.is_empty() && ipa.chars().count() <= MAX_IPA_CHARS)
            .map(str::to_owned)
    };
    (first(&UK_TAGS), first(&US_TAGS))
}

/// Single words the source puts in the family of this one.
fn family(key: &str, raw: &RawLine) -> Vec<String> {
    let mut family: Vec<String> = Vec::new();
    for word in raw
        .related
        .iter()
        .chain(&raw.derived)
        .filter_map(|target| target.word.as_deref())
        .map(str::trim)
    {
        if family.len() == MAX_FAMILY_WORDS {
            break;
        }
        let single = !word.is_empty()
            && !word.contains(char::is_whitespace)
            && word.chars().count() <= MAX_WORD_CHARS;
        if single && headword_key(word) != key && !family.iter().any(|known| known == word) {
            family.push(word.to_owned());
        }
    }
    family
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::dictionary::{Entry, Link, LinkKind, MAX_TEXT_CHARS};

    fn parse(source: Source, line: Value) -> (Vec<Entry>, Vec<Link>) {
        match parse_line(source, &line.to_string()) {
            Line::Found { entries, links } => (entries, links),
            other => panic!("nothing found: {other:?}"),
        }
    }

    fn english(line: Value) -> (Vec<Entry>, Vec<Link>) {
        parse(Source::EnWiktionary, line)
    }

    fn word(senses: Value) -> Value {
        json!({"word": "work", "pos": "verb", "lang_code": "en", "senses": senses})
    }

    fn link(from: &str, to: &str, kind: LinkKind) -> Link {
        Link {
            from_key: from.to_owned(),
            to_key: to.to_owned(),
            kind,
        }
    }

    #[test]
    fn f07_r02_meanings_translations_and_examples_are_read() {
        let mut line = word(json!([{
            "glosses": ["Outer.", "Inner."],
            "translations": [{"code": "vi", "word": "a"}, {"code": "fr", "word": "no"},
                             {"lang_code": "vi", "word": "b"}, {"code": "vi"}],
            "examples": [{"text": "A quote.", "type": "quote"}, {"text": "One.", "type": "example"},
                         {"text": "Two.", "type": "example"}, {"text": "Three.", "type": "example"}]
        }]));
        line["translations"] = json!([
            {"code": "vi", "word": "c", "sense": "toil"},
            {"code": "vi", "word": "d", "sense": "toil"},
            {"code": "vi", "word": "e", "sense": "function"},
            {"code": "vi", "word": "a", "sense": "inner"}
        ]);
        let (entries, _) = english(line);
        let senses = &entries[0].senses;
        assert_eq!(senses[0].meaning_en.as_deref(), Some("Inner."));
        assert_eq!(senses[0].meaning_vi.as_deref(), Some("a, b"));
        assert_eq!(senses[0].examples, ["One.", "Two.", "Three."]);
        // Word-level translations: one sense for each meaning they belong to, no repeats.
        let extra: Vec<_> = senses[1..]
            .iter()
            .map(|sense| (sense.meaning_en.as_deref(), sense.meaning_vi.as_deref()))
            .collect();
        assert_eq!(extra, [(None, Some("c, d")), (None, Some("e"))]);
    }

    #[test]
    fn f07_r02_the_vietnamese_edition_gives_vietnamese_meanings() {
        let (entries, _) = parse(Source::ViWiktionary, word(json!([{"glosses": ["x."]}])));
        assert_eq!(entries[0].senses[0].meaning_vi.as_deref(), Some("x."));
        assert_eq!(entries[0].senses[0].meaning_en, None);
    }

    #[test]
    fn f07_r02_forms_and_spellings_become_links() {
        let (entries, links) = english(word(json!([
            {"glosses": ["past of go"], "form_of": [{"word": "Go"}]},
            {"glosses": ["spelling of werk"], "tags": ["alt-of"], "alt_of": [{"word": "werk"}]}
        ])));
        assert!(entries.is_empty(), "nothing but links");
        assert_eq!(
            links,
            [
                link("work", "go", LinkKind::Form),
                link("work", "werk", LinkKind::Alt)
            ]
        );
    }

    #[test]
    fn f07_r02_a_misspelling_and_an_old_spelling_give_no_link() {
        for tags in [
            json!(["misspelling", "alt-of"]),
            json!(["obsolete", "alt-of"]),
        ] {
            let (entries, links) = english(word(json!([
                {"glosses": ["x"], "tags": tags, "alt_of": [{"word": "other"}]}
            ])));
            assert!(entries.is_empty() && links.is_empty(), "{tags}");
        }
    }

    #[test]
    fn f07_r02_a_colloquial_spelling_gives_no_link() {
        for tag in [
            "pronunciation-spelling",
            "eye-dialect",
            "dialectal",
            "nonstandard",
        ] {
            let (entries, links) = english(word(json!([
                {"glosses": ["x"], "tags": ["alt-of", tag], "alt_of": [{"word": "other"}]}
            ])));
            assert!(entries.is_empty() && links.is_empty(), "{tag}");
        }
        // The same tags on a form still lead to the lemma.
        let (_, links) = english(word(json!([
            {"glosses": ["x"], "tags": ["form-of", "dialectal"], "form_of": [{"word": "go"}]}
        ])));
        assert_eq!(links, [link("work", "go", LinkKind::Form)]);
    }

    #[test]
    fn f07_r02_an_abbreviation_is_a_meaning_of_its_own() {
        let (entries, links) = english(word(json!([
            {"glosses": ["Initialism of x."], "tags": ["alt-of", "initialism"],
             "alt_of": [{"word": "x"}]}
        ])));
        assert_eq!(entries[0].senses.len(), 1);
        assert!(links.is_empty());
    }

    #[test]
    fn f07_r02_sounds_are_read_by_variety_and_stripped() {
        let mut line = word(json!([{"glosses": ["x"]}]));
        line["sounds"] = json!([
            {"ipa": "/untagged/"},
            {"ipa": "[uk]", "tags": ["Received-Pronunciation"]},
            {"ipa": "/second/", "tags": ["UK"]},
            {"ipa": "/us/", "raw_tags": ["M\u{1ef9}"]},
            {"audio": "x.ogg", "tags": ["US"]}
        ]);
        let (entries, _) = english(line);
        assert_eq!(entries[0].ipa_uk.as_deref(), Some("uk"));
        assert_eq!(entries[0].ipa_us.as_deref(), Some("us"));
    }

    #[test]
    fn f07_r02_entries_stay_inside_their_limits() {
        let senses: Vec<Value> = (0..40)
            .map(|number| json!({"glosses": [format!("{number} {}", "y".repeat(600))]}))
            .collect();
        let mut line = word(Value::Array(senses));
        let family: Vec<Value> = (0..30).map(|n| json!({"word": format!("w{n}")})).collect();
        line["derived"] = Value::Array(family);
        line["related"] = json!([{"word": "two words"}, {"word": "Work"}, {"word": "first"}]);
        let (entries, _) = english(line);
        assert_eq!(entries[0].senses.len(), 30);
        let meaning = entries[0].senses[0].meaning_en.clone().unwrap();
        assert_eq!(meaning.chars().count(), MAX_TEXT_CHARS);
        assert_eq!(entries[0].word_family.len(), 20);
        assert_eq!(entries[0].word_family[0], "first");
    }

    #[test]
    fn f07_r02_a_link_to_an_overlong_word_is_left_out() {
        let (entries, links) = english(word(json!([
            {"glosses": ["x"], "tags": ["alt-of"], "alt_of": [{"word": "w".repeat(101)}]}
        ])));
        assert!(entries.is_empty() && links.is_empty());
    }

    #[test]
    fn f07_r02_what_is_not_an_english_word_is_ignored() {
        for line in [
            json!({"word": "London", "pos": "name", "lang_code": "en", "senses": []}),
            json!({"word": "chat", "pos": "noun", "lang_code": "fr"}),
            json!({"title": "a", "redirect": "b"}),
        ] {
            assert_eq!(
                parse_line(Source::EnWiktionary, &line.to_string()),
                Line::Ignored,
                "{line}"
            );
        }
        assert_eq!(parse_line(Source::EnWiktionary, "  "), Line::Ignored);
    }

    #[test]
    fn f07_r02_broken_lines_are_skipped() {
        for line in [
            "{\"word\":",
            "[1]",
            "{\"pos\": \"noun\", \"lang_code\": \"en\"}",
            "{\"word\": \"a\", \"lang_code\": \"en\", \"senses\": 5}",
            "{\"word\": \"a\", \"lang_code\": \"en\", \"senses\": [{\"glosses\": \"x\"}]}",
            "{\"word\": \"a\", \"lang_code\": \"en\", \"sounds\": [5]}",
            "{\"word\": 5, \"lang_code\": \"en\"}",
        ] {
            assert_eq!(
                parse_line(Source::EnWiktionary, line),
                Line::Skipped,
                "{line}"
            );
        }
        let long = "w".repeat(101);
        let line = json!({"word": long, "lang_code": "en", "senses": [{"glosses": ["x"]}]});
        assert_eq!(
            parse_line(Source::EnWiktionary, &line.to_string()),
            Line::Skipped
        );
    }
}
