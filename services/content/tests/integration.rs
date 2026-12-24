#![cfg(test)]

mod support;

mod health;
mod t1_24_tree;
mod t1_25_uploads;
mod t1_26_imports;
mod t1_28_sections;
mod t1_29_complete;
mod t1_30_audio;
mod t1_31_hints;
mod t1_42_client;
mod t1_42_driver;
mod t1_51_snapshot;
mod t1_54_answers;
mod t1_57_evidence;
mod t1_65_seed;
mod t2_10_transcript;
mod t2_23_override;
mod t2_26_classify;
mod t2_26_trash;
mod t2_28_material;
mod t2_28_transcript;
mod t2_31_bad_files;
mod t2_31_embed;
mod t2_31_whole_exam;
mod t2_41_ai_lessons;
mod t2_44_done;
mod t3_14_word_clips;
mod t4_21_listening_parts;
mod t5_25_reviews;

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
