//! A grammar content folder written to a temporary directory, with a valid lesson builder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Value, json};

static COUNTER: AtomicU32 = AtomicU32::new(0);

pub struct Content {
    pub dir: PathBuf,
}

impl Content {
    pub fn empty() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let dir = std::env::temp_dir().join(format!(
            "learn-ielts-grammar-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(dir.join("topics")).unwrap();
        std::fs::create_dir_all(dir.join("reviews")).unwrap();
        Self { dir }
    }

    /// The code list, a map of these topics (in the order given) and one valid lesson each.
    pub fn standard(codes: &[&str]) -> Self {
        let content = Self::empty();
        content.write("error-codes.json", &error_codes());
        content.write(
            "topic-map.json",
            &json!({"topics": codes.iter().map(|code| map_entry(code)).collect::<Vec<_>>()}),
        );
        for code in codes {
            content.write(&format!("topics/{code}.json"), &lesson(code));
        }
        content
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }

    pub fn write(&self, relative: &str, value: &Value) {
        self.write_text(relative, &serde_json::to_string_pretty(value).unwrap());
    }

    pub fn write_text(&self, relative: &str, text: &str) {
        std::fs::write(self.dir.join(relative), text).unwrap();
    }

    pub fn read(&self, relative: &str) -> Value {
        serde_json::from_str(&self.text(relative)).unwrap()
    }

    pub fn text(&self, relative: &str) -> String {
        std::fs::read_to_string(self.dir.join(relative)).unwrap()
    }

    /// The line of the `nth` (from 1) line that holds `needle`.
    pub fn line_of(&self, relative: &str, needle: &str, nth: usize) -> usize {
        self.text(relative)
            .lines()
            .enumerate()
            .filter(|(_, line)| line.contains(needle))
            .nth(nth - 1)
            .map(|(index, _)| index + 1)
            .unwrap_or_else(|| panic!("{needle} not found in {relative}"))
    }

    pub fn edit(&self, relative: &str, change: impl FnOnce(&mut Value)) {
        let mut value = self.read(relative);
        change(&mut value);
        self.write(relative, &value);
    }
}

impl Drop for Content {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn error_codes() -> Value {
    let item = |code: &str| json!({"code": code, "name": {"vi": "Ten", "en": "Name"}});
    json!([
        item("ART-01"),
        item("SVA-01"),
        item("WOR-01"),
        item("CLA-01")
    ])
}

pub fn map_entry(code: &str) -> Value {
    json!({
        "code": code,
        "title": {"vi": "Chu diem", "en": "Topic title"},
        "error_codes": ["SVA-01"],
        "prerequisites": [],
    })
}

pub const KINDS: [&str; 12] = [
    "choose_answer",
    "choose_answer",
    "choose_answer",
    "choose_answer",
    "fill_blank",
    "fill_blank",
    "fill_blank",
    "fix_error",
    "reorder",
    "reorder",
    "combine",
    "rewrite",
];

/// A valid exercise of this kind; `n` (from 1) makes it different from the others.
pub fn exercise(code: &str, n: usize, kind: &str) -> Value {
    let mut item = json!({
        "id": format!("{code}-E{n:02}"),
        "kind": kind,
        "instruction": {"vi": format!("Bai {n}"), "en": format!("Do exercise {n}.")},
        "text": "",
        "options": [],
        "pieces": [],
        "accepted": [],
        "distractors": [],
        "explanation": {"vi": "Vi", "en": "En"},
        "error_code": "SVA-01",
    });
    let fields = match kind {
        "choose_answer" => json!({
            "text": "She ___ home.",
            "options": ["goes", "go", "going"],
            "accepted": ["goes"],
            "distractors": ["go", "going"],
        }),
        "fill_blank" | "verb_form" => json!({
            "text": "He ___ a book.",
            "accepted": ["has"],
        }),
        "fix_error" => json!({
            "text": "She go home.",
            "accepted": ["She goes home."],
        }),
        "reorder" => json!({
            "text": "is / in this river / the water / cold",
            "pieces": ["is", "in this river", "the water", "cold"],
            "accepted": ["The water in this river is cold."],
            "error_code": "WOR-01",
        }),
        "combine" => json!({
            "text": "I was tired. I went to bed.",
            "accepted": ["I was tired, so I went to bed."],
            "error_code": "CLA-01",
        }),
        _ => json!({
            "text": "The boy kicked the ball.",
            "accepted": ["The ball was kicked by the boy."],
        }),
    };
    for (key, value) in fields.as_object().unwrap() {
        item[key] = value.clone();
    }
    item
}

pub fn exercises(code: &str, kinds: &[&str]) -> Value {
    Value::Array(
        kinds
            .iter()
            .enumerate()
            .map(|(index, kind)| exercise(code, index + 1, kind))
            .collect(),
    )
}

pub fn lesson(code: &str) -> Value {
    let level: i64 = code[3..4].parse().unwrap();
    json!({
        "code": code,
        "level": level,
        "title": {"vi": "Chu diem", "en": "Topic title"},
        "error_codes": ["SVA-01"],
        "prerequisites": [],
        "version": 1,
        "origin": "ai_checked",
        "reviewer": null,
        "examples": [
            {"sentence": "She works.", "translation_vi": "Co ay lam viec."},
            {"sentence": "They work.", "translation_vi": "Ho lam viec."},
            {"sentence": "He studies.", "translation_vi": "Anh ay hoc."},
        ],
        "rule": {"vi": "Quy tac ngan.", "en": "A short rule."},
        "common_mistakes": [
            {"wrong": "She go.", "right": "She goes.", "note": {"vi": "a", "en": "b"}},
            {"wrong": "He have.", "right": "He has.", "note": {"vi": "a", "en": "b"}},
        ],
        "exercises": exercises(code, &KINDS),
        "use_task": {"vi": "Viet", "en": "Write"},
        "sources": [{"title": "Book", "url": "https://example.org/a", "licence": "own"}],
    })
}

/// Gives a lesson another code, ids included.
pub fn recode(lesson: &mut Value, code: &str) {
    lesson["code"] = json!(code);
    for (index, item) in lesson["exercises"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        item["id"] = json!(format!("{code}-E{:02}", index + 1));
    }
}
