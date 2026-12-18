#![cfg(test)]
//! The kinds of the contract and the kinds of the code are the same list.

use ai_media::domain::kinds::KINDS;

fn contract(name: &str) -> String {
    let path = format!(
        "{}/../../packages/api/openapi/{name}.yaml",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn kinds_table_matches_the_contract() {
    let text = contract("ai-media");
    let mut in_enum = false;
    let mut names: Vec<String> = Vec::new();
    let mut inside_kind = false;
    for line in text.lines() {
        if line == "    JobKind:" {
            inside_kind = true;
            continue;
        }
        if !inside_kind {
            continue;
        }
        if line.trim_start().starts_with("enum:") {
            in_enum = true;
            continue;
        }
        if in_enum {
            match line.trim_start().strip_prefix("- ") {
                Some(name) => names.push(name.to_owned()),
                None => break,
            }
        }
    }
    let mut code: Vec<String> = KINDS.iter().map(|kind| kind.name.to_owned()).collect();
    names.sort();
    code.sort();
    assert_eq!(names, code);
    for kind in [
        "import.classify",
        "translate.sentences",
        "listening.compose",
        "vocab.autofill",
        "vocab.collocations",
        "grammar.exercises",
        "grammar.feedback",
    ] {
        assert!(code.contains(&kind.to_owned()), "{kind}");
    }
}

#[test]
fn f03_r20_the_learning_contract_has_the_translation_call() {
    let text = contract("learning");
    assert!(text.contains("operationId: translateSectionSentences"));
    assert!(text.contains("/api/v1/listening/sections/{section_id}/translations:"));
}

#[test]
fn f07_r01_the_contract_has_the_vocabulary_shapes_and_the_accent() {
    let text = contract("ai-media");
    for name in [
        "VocabAutofillInput",
        "VocabAutofillOutput",
        "CollocationsInput",
        "CollocationsOutput",
    ] {
        assert!(text.contains(&format!("\n    {name}:\n")), "{name}");
    }
    assert!(text.contains("NO_VOICE"));
}
