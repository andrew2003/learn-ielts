//! The canonical hash of a grammar exercise, for the whole product.
//!
//! The hash is the lower-case hex sha256 of the UTF-8 JSON, with the keys in this alphabetical
//! order and no spaces, of
//! `{"accepted", "instruction_en", "kind", "options", "pieces", "text"}`, where
//! `accepted`, `options` and `pieces` are arrays of strings sorted after [`normalise`], `text` is
//! a string or `null`, and every string is first passed through [`normalise`]:
//! NFC, `’` and `‘` become `'`, runs of white space become one space, the ends are trimmed, the
//! letters are lower-cased, and one trailing `.`, `!` or `?` is removed.
//!
//! `learning` stores this value as the content hash of an exercise and sends the hashes of the
//! exercises a learner did as `avoid`. `ai-media` carries the same rule in its own copy of this
//! file; both copies are pinned by the same golden vector, and a change goes to both.

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

/// The fields of an exercise that make up its identity.
#[derive(Debug, Clone, Copy)]
pub struct HashInput<'a> {
    pub kind: &'a str,
    pub instruction_en: &'a str,
    pub text: Option<&'a str>,
    pub options: &'a [String],
    pub pieces: &'a [String],
    pub accepted: &'a [String],
}

/// Whitespace, quotes, case and one final stop do not make two exercises different.
pub fn normalise(text: &str) -> String {
    let nfc: String = text.nfc().collect();
    let quotes = nfc.replace(['\u{2019}', '\u{2018}'], "'");
    let collapsed = quotes.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = collapsed.to_lowercase();
    let cut = lower
        .strip_suffix(['.', '!', '?'])
        .unwrap_or(&lower)
        .trim_end();
    cut.to_owned()
}

fn json_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| String::from("\"\""))
}

fn sorted_array(items: &[String]) -> String {
    let mut normalised: Vec<String> = items.iter().map(|item| normalise(item)).collect();
    normalised.sort();
    let parts: Vec<String> = normalised.iter().map(|item| json_string(item)).collect();
    format!("[{}]", parts.join(","))
}

/// The text that is hashed.
pub fn canonical_json(input: &HashInput<'_>) -> String {
    let text = input
        .text
        .map_or_else(|| "null".to_owned(), |text| json_string(&normalise(text)));
    format!(
        "{{\"accepted\":{},\"instruction_en\":{},\"kind\":{},\"options\":{},\"pieces\":{},\"text\":{}}}",
        sorted_array(input.accepted),
        json_string(&normalise(input.instruction_en)),
        json_string(&normalise(input.kind)),
        sorted_array(input.options),
        sorted_array(input.pieces),
        text
    )
}

pub fn exercise_hash(input: &HashInput<'_>) -> String {
    let digest = Sha256::digest(canonical_json(input).as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn hash(text: &str, options: &[&str], accepted: &[&str]) -> String {
        exercise_hash(&HashInput {
            kind: "choose_answer",
            instruction_en: "Choose the right word.",
            text: Some(text),
            options: &strings(options),
            pieces: &[],
            accepted: &strings(accepted),
        })
    }

    #[test]
    fn f08_r08_the_hash_is_stable() {
        let base = hash("She ___ to school.", &["go", "goes", "going"], &["goes"]);
        assert_eq!(base.len(), 64);
        assert!(
            base.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        assert_eq!(
            base,
            hash(
                "  She   ___ to\tschool. ",
                &["going", "go", "goes"],
                &["Goes."]
            )
        );
        assert_eq!(
            base,
            hash("she ___ TO school!", &["go", "goes", "going"], &["goes"])
        );
        assert_ne!(
            base,
            hash("She ___ to school.", &["go", "goes", "going"], &["go"])
        );
        assert_ne!(
            base,
            hash("She ___ to work.", &["go", "goes", "going"], &["goes"])
        );
    }

    #[test]
    fn f08_r08_the_canonical_form_is_the_documented_json() {
        let json = canonical_json(&HashInput {
            kind: "reorder",
            instruction_en: "Put the words in order.",
            text: None,
            options: &[],
            pieces: &strings(&["Went", "I"]),
            accepted: &strings(&["I went."]),
        });
        assert_eq!(
            json,
            "{\"accepted\":[\"i went\"],\"instruction_en\":\"put the words in order\",\
             \"kind\":\"reorder\",\"options\":[],\"pieces\":[\"i\",\"went\"],\"text\":null}"
        );
    }

    #[test]
    fn f08_r08_hash_matches_the_ai_media_vector() {
        let golden = "3b34edd1eae515fff091f7b903b1862cacbb3ff005af46124144c14012062868";
        let hash = |instruction: &str, pieces: &[&str], accepted: &str| {
            exercise_hash(&HashInput {
                kind: "reorder",
                instruction_en: instruction,
                text: None,
                options: &[],
                pieces: &strings(pieces),
                accepted: &strings(&[accepted]),
            })
        };
        assert_eq!(
            hash("Put the words in order.", &["Went", "I"], "I went."),
            golden
        );
        assert_eq!(
            hash(
                "  put  the WORDS in order",
                &["i", "went"],
                "I \u{2019}went"
            ),
            hash("put the words in order", &["i", "went"], "I 'went")
        );
        assert_eq!(
            hash("Put the words in order", &["went", "i"], "i went!"),
            golden
        );
    }

    #[test]
    fn f08_r08_normalise_handles_quotes_forms_and_one_final_mark() {
        assert_eq!(normalise("I\u{2019}m  here!"), "i'm here");
        assert_eq!(normalise("e\u{301} done.."), "\u{e9} done.");
        assert_eq!(normalise("Really?"), "really");
        assert_eq!(normalise("  "), "");
    }
}
