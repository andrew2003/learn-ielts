//! Helpers for the grammar kinds: inputs, items the writer could return, the answers of a solver
//! that agrees, and a way to run one job with a scripted model.

use std::sync::Arc;

use ai_media::adapters::AdapterSet;
use ai_media::adapters::fake::ScriptedLlm;
use ai_media::adapters::llm::{LlmPart, LlmRequest};
use ai_media::domain::profile::Profiles;
use ai_media::handlers::grammar_exercises::GrammarExercisesHandler;
use ai_media::handlers::grammar_feedback::GrammarFeedbackHandler;
use ai_media::worker::Registry;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::Api;
use super::files::run_all;

pub const EXERCISES: &str = "grammar.exercises";
pub const FEEDBACK: &str = "grammar.feedback";
pub const CODES: [&str; 5] = ["ART-01", "SVA-01", "WOR-01", "CON-01", "TEN-02"];

/// Fake profiles in which the exercises have a writer model and another one for the solver.
pub fn profiles() -> Profiles {
    let profiles = Profiles::built_in();
    if let Some(mut profile) = profiles.active(EXERCISES) {
        profile.model = "writer-model".to_owned();
        profile
            .params
            .insert("solver_model".to_owned(), json!("solver-model"));
        profiles.set(profile);
    }
    profiles
}

pub fn exercises_input(count: u64) -> Value {
    json!({
        "topic_code": "GR-1-02",
        "level": 1,
        "title_en": "Articles and agreement",
        "error_codes": CODES,
        "rule_en": "Use a before a consonant sound and an before a vowel sound.",
        "count": count,
        "avoid": [],
    })
}

pub fn item(kind: &str, code: &str, text: Option<&str>, accepted: &[&str]) -> Value {
    json!({
        "kind": kind,
        "instruction": {"vi": "Hoan thanh cau.", "en": "Complete the sentence."},
        "text": text,
        "options": [],
        "pieces": [],
        "accepted": accepted,
        "distractors": [],
        "explanation": {"vi": "Vi vi du.", "en": "Because of the rule."},
        "error_code": code,
    })
}

pub fn fill(tag: &str) -> Value {
    item(
        "fill_blank",
        "SVA-01",
        Some(&format!("{tag} she ___ to school every day.")),
        &["goes"],
    )
}

pub fn choose(tag: &str) -> Value {
    let mut value = item(
        "choose_answer",
        "SVA-01",
        Some(&format!("{tag} She ___ a book.")),
        &["reads"],
    );
    value["options"] = json!(["read", "reads", "reading"]);
    value["distractors"] = json!(["read", "reading"]);
    value
}

pub fn reorder(tag: &str) -> Value {
    let mut value = item(
        "reorder",
        "WOR-01",
        None,
        &[&format!("{tag} I went home yesterday")],
    );
    value["pieces"] = json!([tag, "I", "went", "home", "yesterday"]);
    value
}

pub fn combine(tag: &str) -> Value {
    let mut value = item(
        "combine",
        "CON-01",
        Some(&format!("{tag} I was tired.\nI went to bed early.")),
        &["I was tired so I went to bed early."],
    );
    value["instruction"]["en"] = json!("Join the sentences with so.");
    value
}

/// What a solver that agrees with the key of every item says.
pub fn agree(items: &[Value]) -> String {
    let answers: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            json!({"id": (index + 1).to_string(), "answers": item["accepted"],
                   "tests_code": true})
        })
        .collect();
    json!({"answers": answers}).to_string()
}

pub fn writer(items: &[Value]) -> String {
    json!({"items": items}).to_string()
}

/// The hash of an item as the documentation defines it, written out here by hand.
pub fn expected_hash(item: &Value) -> String {
    fn norm(text: &str) -> String {
        let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let lower = collapsed.to_lowercase();
        lower
            .strip_suffix(['.', '!', '?'])
            .unwrap_or(&lower)
            .trim_end()
            .to_owned()
    }
    fn array(value: &Value) -> String {
        let mut list: Vec<String> = value
            .as_array()
            .map(|items| items.iter().filter_map(Value::as_str).map(norm).collect())
            .unwrap_or_default();
        list.sort();
        serde_json::to_string(&list).unwrap()
    }
    let text = item["text"].as_str().map_or_else(
        || "null".to_owned(),
        |text| serde_json::to_string(&norm(text)).unwrap(),
    );
    let canonical = format!(
        "{{\"accepted\":{},\"instruction_en\":{},\"kind\":{},\"options\":{},\"pieces\":{},\"text\":{}}}",
        array(&item["accepted"]),
        serde_json::to_string(&norm(item["instruction"]["en"].as_str().unwrap())).unwrap(),
        serde_json::to_string(item["kind"].as_str().unwrap()).unwrap(),
        array(&item["options"]),
        array(&item["pieces"]),
        text
    );
    Sha256::digest(canonical.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn parts_text(request: &LlmRequest) -> String {
    request
        .parts
        .iter()
        .filter_map(|part| match part {
            LlmPart::Text(text) => Some(text.as_str()),
            LlmPart::Image { .. } => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn scripted(replies: Vec<String>) -> Arc<ScriptedLlm> {
    Arc::new(ScriptedLlm::new(replies.into_iter().map(Ok).collect()))
}

pub fn registry(llm: Arc<ScriptedLlm>) -> Registry {
    let adapters = Arc::new(AdapterSet::fake().with_llm(llm));
    Registry::new()
        .with(
            EXERCISES,
            Arc::new(GrammarExercisesHandler::new(adapters.clone())),
        )
        .with(FEEDBACK, Arc::new(GrammarFeedbackHandler::new(adapters)))
}

/// Creates a job with its own resource type and priority and returns its id.
pub async fn submit_as(
    api: &Api,
    kind: &str,
    priority: &str,
    resource_type: &str,
    user: Option<Uuid>,
    input: Value,
) -> Uuid {
    let mut body = json!({
        "kind": kind,
        "priority": priority,
        "resource": {"type": resource_type, "id": Uuid::now_v7()},
        "input": input,
    });
    if let Some(user) = user {
        body["user_id"] = json!(user);
    }
    let reply = api.create("content", &body).await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    Uuid::parse_str(reply.json()["job_id"].as_str().unwrap_or_default()).unwrap()
}

/// Runs one `grammar.exercises` job (priority minutes) with this script.
pub async fn run_exercises(
    api: &Api,
    input: Value,
    replies: Vec<String>,
) -> (Uuid, Arc<ScriptedLlm>) {
    let llm = scripted(replies);
    let job = submit_as(api, EXERCISES, "minutes", "grammar_request", None, input).await;
    run_all(api, registry(llm.clone())).await;
    (job, llm)
}

/// Runs one `grammar.feedback` job with this script.
pub async fn run_feedback(
    api: &Api,
    user: Option<Uuid>,
    input: Value,
    replies: Vec<String>,
) -> (Uuid, Arc<ScriptedLlm>) {
    let llm = scripted(replies);
    let job = submit_as(api, FEEDBACK, "now", "grammar_answer", user, input).await;
    run_all(api, registry(llm.clone())).await;
    (job, llm)
}

/// Puts items into the pool of `topic` as they would have been stored: the oldest first.
pub async fn seed_pool(api: &Api, topic: &str, items: &[Value]) -> Vec<String> {
    let level: i16 = topic[3..4].parse().unwrap();
    let mut hashes = Vec::new();
    for (index, source) in items.iter().enumerate() {
        let hash = expected_hash(source);
        let mut content = source.clone();
        content["hash"] = json!(hash);
        content["origin"] = json!("ai_generated");
        content["ai"] = json!(true);
        sqlx::query(
            "INSERT INTO grammar_exercise_pool \
             (hash, topic_code, level, error_code, kind, content, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(&hash)
        .bind(topic)
        .bind(level)
        .bind(source["error_code"].as_str().unwrap())
        .bind(source["kind"].as_str().unwrap())
        .bind(&content)
        .bind(api.now() + time::Duration::seconds(i64::try_from(index).unwrap()))
        .execute(&api.db.pool)
        .await
        .unwrap();
        hashes.push(hash);
    }
    hashes
}
