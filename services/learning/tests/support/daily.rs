//! Helpers of the Today, planner and daily session tests: a small catalogue of published
//! topics, errors written straight into the tables, and the calls of the unit.

use learning::identity::fake::FakeIdentity;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::grammar_files::Content;
use super::grammar_sessions::{self, at, key, publish};
use super::{Api, Reply};
use axum::body::Body;
use axum::http::Request;
use common::auth::{InternalClaims, Role};

pub const VN: &str = "Asia/Ho_Chi_Minh";
pub const NOW: &str = "2027-03-10T03:00:00Z";

/// `(code, error codes of the topic, English title)`.
pub type Spec = (&'static str, &'static [&'static str], &'static str);

pub const STANDARD: [Spec; 4] = [
    ("GR-1-01", &["SVA-01"], "Subject verb agreement"),
    ("GR-2-04", &["ART-01"], "Articles: a, an, the"),
    ("GR-2-05", &["ART-01", "WOR-01"], "Word order"),
    ("GR-4-01", &["CLA-01"], "Complex clauses"),
];

/// Publishes these topics (each with the lesson of the test folder) and puts the clock at
/// [`NOW`]. The learner's zone is Vietnam unless a test says otherwise.
pub async fn catalog(api: &Api, specs: &[Spec]) -> Content {
    let codes: Vec<&str> = specs.iter().map(|spec| spec.0).collect();
    let content = Content::standard(&codes);
    content.edit("topic-map.json", |map| {
        for (entry, spec) in map["topics"].as_array_mut().unwrap().iter_mut().zip(specs) {
            entry["error_codes"] = json!(spec.1);
            entry["title"] = json!({"vi": format!("Chu diem {}", spec.0), "en": spec.2});
        }
    });
    for spec in specs {
        content.edit(&format!("topics/{}.json", spec.0), |lesson| {
            lesson["error_codes"] = json!(spec.1);
            lesson["title"] = json!({"vi": format!("Chu diem {}", spec.0), "en": spec.2});
        });
    }
    publish(api, &content, &codes, 1).await;
    api.clock.set(at(NOW));
    content
}

pub async fn standard(api: &Api) -> Content {
    catalog(api, &STANDARD).await
}

impl Api {
    /// A request with any method; the body and the extra headers are optional.
    pub async fn call_as(
        &self,
        method: &str,
        user_id: Uuid,
        path: &str,
        body: Option<&Value>,
        headers: &[(&str, &str)],
    ) -> Reply {
        let claims =
            InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), self.now())
                .with_user(
                    user_id,
                    Uuid::now_v7(),
                    Uuid::now_v7(),
                    vec![Role::Learner],
                    vec![],
                );
        let token = self.internal_key.sign(&claims).unwrap();
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("X-Internal-Auth", token);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let body = match body {
            Some(value) => {
                request = request.header("Content-Type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        self.send(request.body(body).unwrap()).await
    }

    pub async fn put_as(
        &self,
        user_id: Uuid,
        path: &str,
        body: &Value,
        key: Option<&str>,
    ) -> Reply {
        match key {
            Some(key) => {
                self.call_as(
                    "PUT",
                    user_id,
                    path,
                    Some(body),
                    &[("Idempotency-Key", key)],
                )
                .await
            }
            None => self.call_as("PUT", user_id, path, Some(body), &[]).await,
        }
    }

    /// The learner's profile as `identity` answers it from now on.
    pub fn profile(&self, tz: &str, minutes: i16) {
        self.identity
            .answer(FakeIdentity::profile_of(1, tz, minutes));
    }
}

pub async fn today(api: &Api, user: Uuid) -> Value {
    let reply = api.get_as(user, "/api/v1/grammar/today").await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

pub fn kinds(today: &Value) -> Vec<(String, String)> {
    today["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["kind"].as_str().unwrap().to_owned(),
                item["topic_code"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

async fn exercise_of(api: &Api, topic: &str) -> Uuid {
    sqlx::query_scalar(
        "SELECT exercise_id FROM grammar_exercises WHERE topic_code = $1 AND kind <> 'own_sentence' \
         ORDER BY source_ref LIMIT 1",
    )
    .bind(topic)
    .fetch_one(&api.db.pool)
    .await
    .unwrap()
}

/// A finished session of the learner on the topic, made by hand, and the answer in it. Returns
/// `(session_id, exercise_id)`.
async fn seed_session(api: &Api, user: Uuid, topic: &str, when: OffsetDateTime) -> (Uuid, Uuid) {
    let session_id = Uuid::now_v7();
    let exercise_id = exercise_of(api, topic).await;
    sqlx::query(
        "INSERT INTO grammar_sessions (session_id, user_id, topic_code, mode, lesson_version, \
         step, state, summary, started_at, updated_at, finished_at) \
         VALUES ($1, $2, $3, 'lesson', 1, 'wrap_up', 'finished', '{}', $4, $4, $4)",
    )
    .bind(session_id)
    .bind(user)
    .bind(topic)
    .bind(when)
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grammar_session_exercises (session_id, position, exercise_id) VALUES ($1, 0, $2)")
        .bind(session_id)
        .bind(exercise_id)
        .execute(&api.db.pool)
        .await
        .unwrap();
    (session_id, exercise_id)
}

/// A wrong, counted answer with this error code, given at `when`. Returns the answer id.
pub async fn seed_wrong(api: &Api, user: Uuid, topic: &str, code: &str, when: &str) -> Uuid {
    let when = at(when);
    let (session_id, exercise_id) = seed_session(api, user, topic, when).await;
    let answer_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO grammar_answers (answer_id, session_id, user_id, exercise_id, op_id, value, \
         correct, counted, error_code, created_at) \
         VALUES ($1, $2, $3, $4, $5, '\"zzz\"', false, true, $6, $7)",
    )
    .bind(answer_id)
    .bind(session_id)
    .bind(user)
    .bind(exercise_id)
    .bind(Uuid::now_v7())
    .bind(code)
    .bind(when)
    .execute(&api.db.pool)
    .await
    .unwrap();
    answer_id
}

/// Several wrong answers with the same code on the same topic.
pub async fn seed_wrongs(api: &Api, user: Uuid, topic: &str, code: &str, whens: &[&str]) {
    for when in whens {
        seed_wrong(api, user, topic, code, when).await;
    }
}

/// An own-sentence comment with one issue of this code.
pub async fn seed_issue(
    api: &Api,
    user: Uuid,
    topic: &str,
    code: &str,
    when: &str,
    disputed: bool,
    needs_check: bool,
) {
    let when = at(when);
    let (session_id, exercise_id) = seed_session(api, user, topic, when).await;
    let feedback = json!({
        "needs_check": needs_check,
        "issues": [{"quote": "x", "error_code": code, "correction": "y", "explanation": "z"}],
    });
    sqlx::query(
        "INSERT INTO grammar_answers (answer_id, session_id, user_id, exercise_id, op_id, value, \
         correct, counted, feedback_state, feedback, disputed_at, created_at) \
         VALUES ($1, $2, $3, $4, $5, '\"I has a cat.\"', NULL, false, 'done', $6, $7, $8)",
    )
    .bind(Uuid::now_v7())
    .bind(session_id)
    .bind(user)
    .bind(exercise_id)
    .bind(Uuid::now_v7())
    .bind(sqlx::types::Json(feedback))
    .bind(disputed.then_some(when))
    .bind(when)
    .execute(&api.db.pool)
    .await
    .unwrap();
}

/// What takes a row of the error log out of the count.
#[derive(Default, Clone, Copy)]
pub struct Flags {
    pub excluded: Option<&'static str>,
    pub disputed: bool,
    pub removed: bool,
}

/// A row of the error log with a code, as the grading of an attempt leaves it.
pub async fn seed_instance(
    api: &Api,
    user: Uuid,
    code: &str,
    when: &str,
    pattern: Option<Uuid>,
    flags: Flags,
) {
    let Flags {
        excluded,
        disputed,
        removed,
    } = flags;
    let when = at(when);
    sqlx::query(
        "INSERT INTO error_instances (id, user_id, pattern_id, skill, attempt_id, question_id, \
         question_number, test_id, section_id, mode, code, excluded_reason, disputed_at, \
         removed_at, removed_reason, occurred_at, created_at, updated_at) \
         VALUES ($1, $2, $3, 'listening', $4, $5, 3, $6, $7, 'practice', $8, $9, $10, $11, $12, \
                 $13, $13, $13)",
    )
    .bind(Uuid::now_v7())
    .bind(user)
    .bind(pattern)
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(code)
    .bind(excluded)
    .bind(disputed.then_some(when))
    .bind(removed.then_some(when))
    .bind(removed.then_some("REGRADED_CORRECT"))
    .bind(when)
    .execute(&api.db.pool)
    .await
    .unwrap();
}

/// An open error pattern with this code; returns its id.
pub async fn seed_pattern(api: &Api, user: Uuid, code: &str) -> Uuid {
    let id = Uuid::now_v7();
    let when = api.now();
    sqlx::query(
        "INSERT INTO error_patterns (id, user_id, skill, code, cause, status, status_changed_at, \
         first_seen_at, last_seen_at, created_at, updated_at) \
         VALUES ($1, $2, 'listening', $3, 'UNKNOWN_WORD', 'new', $4, $4, $4, $4, $4)",
    )
    .bind(id)
    .bind(user)
    .bind(code)
    .bind(when)
    .execute(&api.db.pool)
    .await
    .unwrap();
    id
}

pub async fn place_at(api: &Api, user: Uuid, level: i16) {
    sqlx::query(
        "INSERT INTO grammar_placements (user_id, state, level, question_ids, asked, correct, \
         created_at, updated_at) VALUES ($1, 'done', $2, '{}', 0, 0, $3, $3)",
    )
    .bind(user)
    .bind(level)
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();
}

/// A learner who finished the lesson of the topic through the API.
pub async fn learn(api: &Api, user: Uuid, topic: &str) {
    let reply = grammar_sessions::start_topic(api, user, topic, "lesson").await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let session = reply.json();
    grammar_sessions::finish_all(api, user, &session).await;
}

pub fn new_key() -> String {
    key()
}
