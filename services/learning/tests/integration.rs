#![cfg(test)]

mod support;

mod t2_01_events;
mod t2_01_nats;
mod t2_01_service;
mod t2_04_diagnosis;
mod t2_05_diagnosis;
mod t2_06_apply;
mod t2_07_patterns;
mod t2_08_disputes;
mod t2_08_stats;
mod t2_10_http_ports;
mod t2_10_transcript;
mod t2_15_dictation;
mod t2_34_activity;
mod t2_36_translations;
mod t2_43_level;
mod t3_02_cards;
mod t3_03_import;
mod t3_03_lookup;
mod t3_03_measure;
mod t3_05_autofill;
mod t3_05_cards;
mod t3_05_http_ports;
mod t3_05_measure;
mod t3_06_card_import;
mod t3_07_reviews;
mod t3_08_queue;
mod t3_09_sync;
mod t3_10_card_audio;
mod t3_10_error_words;
mod t3_10_http_ports;
mod t3_10_keywords;
mod t3_10_sentence_check;
mod t3_10_suggestions;
mod t3_10_vocab_progress;
mod t3_11_decks;
mod t3_27_collocations;
mod t3_27_sessions;
mod t4_02_grammar;
mod t4_03_grammar_cli;
mod t4_03_grammar_load;
mod t4_04_grammar_sessions;
mod t4_05_grammar_answers;
mod t4_08_grammar_mastery;
mod t4_09_today;
mod t4_10_placement;
mod t4_14_grammar_games;
mod t4_15_reports;
mod t4_17_planner;
mod t4_18_daily;
mod t4_21_guided;
mod t4_21_http_ports;
mod t4_40_study_plan;
mod t5_02_study_days;
mod t5_03_streak;
mod t5_06_notify;
mod t5_12_progress;
mod t5_20_pack;
mod t5_20_sync;
mod t5_22_audit;
mod t5_43_fsrs;

/// Test files are not discovered on their own: each one is a module here or a target of the
/// manifest, or it would never run.
#[test]
fn every_test_file_is_built() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let suite = include_str!("integration.rs");
    let manifest = include_str!("../Cargo.toml");
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap();
        let module = format!("\nmod {stem};\n");
        let target = format!("path = \"tests/{stem}.rs\"");
        if stem != "integration" && !suite.contains(&module) && !manifest.contains(&target) {
            missing.push(stem.to_owned());
        }
    }
    assert_eq!(missing, Vec::<String>::new());
}
