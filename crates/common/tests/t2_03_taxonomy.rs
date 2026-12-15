use std::collections::HashSet;

use common::taxonomy::{
    Accent, Cause, ErrorCode, ErrorCodeGroup, ListeningContext, QuestionType, Skill,
    TAXONOMY_VERSION, Taxonomy, Topic, resolve_cause, resolve_error_code, resolve_question_type,
    resolve_topic,
};
use serde_json::Value;

fn unique<T: std::hash::Hash + Eq + Copy>(items: &[T]) -> bool {
    let set: HashSet<T> = items.iter().copied().collect();
    set.len() == items.len()
}

fn is_upper_code(text: &str) -> bool {
    !text.is_empty()
        && text.starts_with(|c: char| c.is_ascii_uppercase())
        && text
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

fn is_slug(text: &str) -> bool {
    !text.is_empty()
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[test]
fn f08_r03_every_taxonomy_list_is_unique_and_round_trips() {
    assert_eq!(TAXONOMY_VERSION, 1);

    assert!(unique(Skill::ALL));
    for item in Skill::ALL {
        assert_eq!(Skill::parse(item.as_str()), Some(*item));
        assert!(is_slug(item.as_str()), "{item:?}");
    }
    assert!(unique(Cause::ALL));
    for item in Cause::ALL {
        assert_eq!(Cause::parse(item.as_str()), Some(*item));
        assert!(is_upper_code(item.as_str()), "{item:?}");
    }
    assert!(unique(ErrorCodeGroup::ALL));
    assert_eq!(ErrorCodeGroup::ALL.len(), 17);
    for item in ErrorCodeGroup::ALL {
        assert_eq!(ErrorCodeGroup::parse(item.as_str()), Some(*item));
        assert_eq!(item.as_str().len(), 3);
        assert!(is_upper_code(item.as_str()), "{item:?}");
    }
    assert!(unique(Topic::ALL));
    assert_eq!(Topic::ALL.len(), 20);
    for item in Topic::ALL {
        assert_eq!(Topic::parse(item.as_str()), Some(*item));
        assert!(is_slug(item.as_str()), "{item:?}");
    }
    assert!(unique(ListeningContext::ALL));
    for item in ListeningContext::ALL {
        assert_eq!(ListeningContext::parse(item.as_str()), Some(*item));
        assert!(is_slug(item.as_str()));
    }
    assert!(unique(Accent::ALL));
    for item in Accent::ALL {
        assert_eq!(Accent::parse(item.as_str()), Some(*item));
        assert!(is_slug(item.as_str()));
    }
    assert!(unique(QuestionType::ALL));
    for item in QuestionType::ALL {
        assert_eq!(
            QuestionType::parse(item.skill(), item.as_str()),
            Some(*item),
            "{item:?}"
        );
        assert!(is_slug(item.as_str()), "{item:?}");
    }
    for skill in Skill::ALL {
        let slugs: Vec<&str> = QuestionType::for_skill(*skill)
            .map(QuestionType::as_str)
            .collect();
        assert!(!slugs.is_empty());
        assert_eq!(slugs.iter().collect::<HashSet<_>>().len(), slugs.len());
    }
}

#[test]
fn f08_r03_causes_of_each_skill() {
    let codes = |skill| -> Vec<&'static str> {
        Cause::for_skill(skill)
            .iter()
            .map(|cause| cause.as_str())
            .collect()
    };
    for skill in Skill::ALL {
        let list = codes(*skill);
        for shared in ["CARELESS", "OTHER", "NEEDS_CHECK"] {
            assert!(list.contains(&shared), "{skill:?} {shared}");
        }
        assert!(unique(Cause::for_skill(*skill)));
    }
    assert_eq!(
        codes(Skill::Listening)[3..],
        [
            "SPELLING",
            "TRAP",
            "UNKNOWN_WORD",
            "NOT_HEARD",
            "TOO_FAST",
            "NOT_IN_TIME"
        ]
    );
    assert_eq!(codes(Skill::Reading).len(), 3 + 7);
    assert!(codes(Skill::Reading).contains(&"TFNG_CONFUSION"));
    assert_eq!(codes(Skill::Writing)[3..], ["OFF_TOPIC", "COHERENCE"]);
    assert_eq!(codes(Skill::Speaking)[3..], ["PRONUNCIATION", "HESITATION"]);
    let all: HashSet<&str> = Skill::ALL.iter().flat_map(|s| codes(*s)).collect();
    assert_eq!(all.len(), Cause::ALL.len());
}

#[test]
fn f03_r10_listening_slugs_match_the_ten_in_use() {
    let pinned: HashSet<&str> = [
        "form_completion",
        "note_completion",
        "multiple_choice",
        "multiple_choice_many",
        "map_labelling",
        "short_answer",
        "matching",
        "sentence_completion",
        "table_completion",
        "diagram_labelling",
    ]
    .into_iter()
    .collect();
    let listed: HashSet<&str> = QuestionType::for_skill(Skill::Listening)
        .map(QuestionType::as_str)
        .collect();
    assert_eq!(listed, pinned);
    assert_eq!(QuestionType::for_skill(Skill::Listening).count(), 10);
}

#[test]
fn f08_r03_question_type_lists_of_the_other_skills() {
    let slugs = |skill| -> Vec<&'static str> {
        QuestionType::for_skill(skill)
            .map(QuestionType::as_str)
            .collect()
    };
    assert_eq!(slugs(Skill::Reading).len(), 9);
    assert_eq!(slugs(Skill::Writing).len(), 12);
    assert_eq!(slugs(Skill::Speaking).len(), 9);
    assert!(slugs(Skill::Reading).contains(&"matching_sentence_endings"));
    assert!(slugs(Skill::Writing).contains(&"two_part_question"));
    assert!(slugs(Skill::Speaking).contains(&"part3_prediction"));
    assert_eq!(
        QuestionType::parse(Skill::Reading, "multiple_choice").map(QuestionType::skill),
        Some(Skill::Reading)
    );
    assert_eq!(
        QuestionType::parse(Skill::Listening, "multiple_choice").map(QuestionType::skill),
        Some(Skill::Listening)
    );
    assert_eq!(QuestionType::parse(Skill::Listening, "line_graph"), None);
}

#[test]
fn f08_r03_error_code_shape() {
    for good in ["ART-01", "OTH-00", "SPE-99", "COL-10"] {
        let code = ErrorCode::parse(good).unwrap_or_else(|| panic!("{good}"));
        assert_eq!(code.to_string(), good);
    }
    for bad in [
        "ART-00", "ART-1", "art-01", "ZZZ-01", "ART-100", "ART_01", "", "ART-0a", "ART-+1",
        "OTH-0", " ART-01",
    ] {
        assert_eq!(ErrorCode::parse(bad), None, "{bad:?}");
    }
    let json = serde_json::to_string(&ErrorCode::FALLBACK).unwrap();
    assert_eq!(json, "\"OTH-00\"");
    assert_eq!(
        serde_json::from_str::<ErrorCode>("\"ART-01\"")
            .map(|c| c.number())
            .ok(),
        Some(1)
    );
    assert!(serde_json::from_str::<ErrorCode>("\"ART-00\"").is_err());
}

#[test]
fn f08_r03_serde_uses_the_code_string() {
    assert_eq!(
        serde_json::to_string(&Cause::NeedsCheck).unwrap(),
        "\"NEEDS_CHECK\""
    );
    assert_eq!(
        serde_json::from_str::<Cause>("\"TRAP\"").ok(),
        Some(Cause::Trap)
    );
    assert!(serde_json::from_str::<Cause>("\"trap\"").is_err());
    assert_eq!(
        serde_json::to_string(&Skill::Writing).unwrap(),
        "\"writing\""
    );
    assert_eq!(
        serde_json::to_string(&QuestionType::ListeningMatching).unwrap(),
        "\"matching\""
    );
}

#[test]
fn f01_r10_unknown_label_becomes_other_or_needs_check() {
    let long = "x".repeat(65);
    let cause = |skill, label: &str| {
        let r = resolve_cause(skill, label);
        (r.value.as_str(), r.needs_check)
    };
    assert_eq!(cause(Skill::Listening, "Trap"), ("TRAP", false));
    assert_eq!(
        cause(Skill::Listening, "  not heard "),
        ("NOT_HEARD", false)
    );
    assert_eq!(cause(Skill::Listening, "too-fast"), ("TOO_FAST", false));
    assert_eq!(cause(Skill::Listening, "sloppy"), ("NEEDS_CHECK", true));
    assert_eq!(cause(Skill::Writing, "TRAP"), ("NEEDS_CHECK", true));
    assert_eq!(cause(Skill::Reading, "TRAP"), ("NEEDS_CHECK", true));
    assert_eq!(cause(Skill::Reading, "paraphrase"), ("PARAPHRASE", false));
    assert_eq!(cause(Skill::Speaking, "Hesitation"), ("HESITATION", false));
    assert_eq!(cause(Skill::Listening, "other"), ("OTHER", false));
    assert_eq!(cause(Skill::Listening, ""), ("NEEDS_CHECK", true));
    assert_eq!(cause(Skill::Listening, "   "), ("NEEDS_CHECK", true));
    assert_eq!(cause(Skill::Listening, &long), ("NEEDS_CHECK", true));
    let limit = "A".repeat(64);
    assert_eq!(cause(Skill::Listening, &limit), ("NEEDS_CHECK", true));

    let code = resolve_error_code("ZZZ-01");
    assert_eq!(
        (code.value.to_string(), code.needs_check),
        ("OTH-00".to_owned(), true)
    );
    let code = resolve_error_code(" art-01 ");
    assert_eq!(
        (code.value.to_string(), code.needs_check),
        ("ART-01".to_owned(), false)
    );
    let code = resolve_error_code("ART-00");
    assert!(code.needs_check);
    assert_eq!(code.value, ErrorCode::FALLBACK);
    assert!(resolve_error_code("").needs_check);
    assert!(resolve_error_code(&long).needs_check);
    assert!(!resolve_error_code("OTH-00").needs_check);

    let topic = resolve_topic("space travel");
    assert_eq!((topic.value, topic.needs_check), (Topic::General, true));
    let topic = resolve_topic("Health Fitness");
    assert_eq!(
        (topic.value, topic.needs_check),
        (Topic::HealthFitness, false)
    );
    assert!(resolve_topic("").needs_check);
    assert!(resolve_topic(&long).needs_check);
    assert_eq!(resolve_topic(&long).value, Topic::General);

    let kind = resolve_question_type(Skill::Listening, "Form Completion");
    assert_eq!(
        (kind.value.map(QuestionType::as_str), kind.needs_check),
        (Some("form_completion"), false)
    );
    let kind = resolve_question_type(Skill::Listening, "line_graph");
    assert_eq!((kind.value, kind.needs_check), (None, true));
    let kind = resolve_question_type(Skill::Writing, "Line-Graph");
    assert_eq!(kind.value, Some(QuestionType::WritingLineGraph));
    assert!(resolve_question_type(Skill::Reading, "").needs_check);
    assert!(resolve_question_type(Skill::Reading, &long).needs_check);
}

fn walk(value: &Value, path: &str, checked: &mut usize) {
    match value {
        Value::Array(items) => {
            let strings: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            if strings.len() == items.len() {
                let set: HashSet<&&str> = strings.iter().collect();
                assert_eq!(set.len(), strings.len(), "duplicate in {path}");
                *checked += 1;
            }
        }
        Value::Object(map) => {
            for (key, inner) in map {
                walk(inner, &format!("{path}.{key}"), checked);
            }
        }
        _ => {}
    }
}

#[test]
fn f08_r03_current_taxonomy_serialises_without_duplicates() {
    let taxonomy = Taxonomy::current();
    assert_eq!(taxonomy.version, TAXONOMY_VERSION);
    let json = serde_json::to_value(&taxonomy).unwrap();
    assert_eq!(json["version"], 1);
    let mut checked = 0;
    walk(&json, "$", &mut checked);
    assert_eq!(
        checked,
        4 + 4 + 5,
        "skills, 4 cause lists, groups, 4 type lists, topics, contexts, accents"
    );
    assert_eq!(json["causes"]["listening"][4], "TRAP");
    assert_eq!(json["question_types"]["reading"][1], "true_false_not_given");
    assert_eq!(json["topics"].as_array().map(Vec::len), Some(20));
}
