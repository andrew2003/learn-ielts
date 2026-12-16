#![cfg(test)]

mod support;

use std::sync::Arc;

use ai_media::adapters::AdapterSet;
use ai_media::adapters::object_store::MemoryStore;
use ai_media::adapters::tts::{ScriptedTts, Speech, wav_duration_ms};
use ai_media::domain::codes::{JobCode, JobError};
use ai_media::domain::profile::Profiles;
use ai_media::domain::tts::{KIND, text_sha256};
use ai_media::handlers::tts::TtsHandler;
use ai_media::worker::Registry;
use serde_json::{Value, json};
use support::files::{capture_logs, everything_stored, result_of, run_all};
use support::{Api, Caller, Reply, post};
use uuid::Uuid;

const DEFAULT_VOICE: &str = "fake-us-1";
const UK: &str = "fake-uk-1";

struct Speech4 {
    api: Api,
    store: Arc<MemoryStore>,
    engine: Arc<ScriptedTts>,
}

impl Speech4 {
    async fn new(engine: ScriptedTts) -> Self {
        Self {
            api: Api::new().await,
            store: Arc::new(MemoryStore::new()),
            engine: Arc::new(engine),
        }
    }

    fn registry(&self) -> Registry {
        Registry::new().with(
            KIND,
            Arc::new(TtsHandler::new(
                self.store.clone(),
                Arc::new(AdapterSet::fake().with_tts(self.engine.clone())),
            )),
        )
    }

    async fn call(&self, service: &str, body: &Value) -> Reply {
        self.api
            .send(
                self.api
                    .as_service(post("/internal/v1/tts").fresh_key().json(body), service),
            )
            .await
    }

    async fn speak(&self, body: &Value) -> Reply {
        self.call("content", body).await
    }

    async fn run(&self) -> usize {
        run_all(&self.api, self.registry()).await
    }

    async fn rows(&self) -> i64 {
        self.api.db.count("SELECT count(*) FROM tts_audio").await
    }

    async fn jobs(&self) -> i64 {
        self.api
            .db
            .count("SELECT count(*) FROM jobs WHERE kind = 'tts.synthesize'")
            .await
    }
}

fn system(text: &str) -> Value {
    json!({"unit": "sentence", "text": text, "owner": "system"})
}

fn user(text: &str, who: Uuid) -> Value {
    json!({"unit": "sentence", "text": text, "owner": "user", "user_id": who})
}

fn job_id(reply: &Reply) -> Uuid {
    assert_eq!(reply.status, 202, "{}", reply.text());
    Uuid::parse_str(reply.json()["job_id"].as_str().unwrap()).unwrap()
}

fn errors(reply: &Reply) -> Vec<(String, String)> {
    assert_eq!(reply.status, 422, "{}", reply.text());
    reply.json()["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["field"].as_str().unwrap().to_owned(),
                e["code"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn transient() -> JobError {
    JobError::retryable(JobCode::ProviderUnavailable)
}

fn refused() -> JobError {
    JobError::permanent(JobCode::ProviderRejected)
}

#[tokio::test]
async fn f03_r04_same_text_and_voice_is_made_once() {
    let run = Speech4::new(ScriptedTts::default()).await;
    let body = system("Please write your name.");
    let first = run.speak(&body).await;
    let id = job_id(&first);
    assert_eq!(run.run().await, 1);
    assert_eq!(run.api.state_of(id).await, "succeeded");
    let made = result_of(&run.api, id).await;
    assert_eq!(made["schema"], "tts_audio@1");

    let second = run.speak(&body).await;
    assert_eq!(second.status, 200, "{}", second.text());
    assert_eq!(second.json()["audio_id"], made["output"]["audio_id"]);
    assert_eq!(second.json()["fallback"], false);
    assert_eq!(second.json()["label"], "AI_VOICE");
    let third = run.speak(&body).await;
    assert_eq!(third.json()["audio_id"], second.json()["audio_id"]);
    assert_eq!(run.engine.call_count(), 1);
    assert_eq!(run.jobs().await, 1);
    assert_eq!(run.rows().await, 1);
}

#[tokio::test]
async fn f03_r04_two_requests_while_running_share_one_job() {
    let run = Speech4::new(ScriptedTts::default()).await;
    let body = system("Where is the harbour?");
    let one = job_id(&run.speak(&body).await);
    let two = job_id(&run.speak(&body).await);
    assert_eq!(one, two);
    assert_eq!(run.jobs().await, 1);
    run.run().await;
    assert_eq!(run.rows().await, 1);
    assert_eq!(run.store.keys().len(), 1);
    assert_eq!(run.engine.call_count(), 1);
}

#[tokio::test]
async fn f03_r04_another_user_gets_own_audio_and_system_text_is_shared() {
    let run = Speech4::new(ScriptedTts::default()).await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let text = "A private sentence of a book.";
    let for_a = job_id(&run.speak(&user(text, a)).await);
    let for_b = job_id(&run.speak(&user(text, b)).await);
    assert_ne!(for_a, for_b);
    run.run().await;
    assert_eq!(run.rows().await, 2);
    assert_eq!(run.engine.call_count(), 2);
    let keys = run.store.keys();
    assert_eq!(keys.len(), 2);
    assert!(keys.iter().any(|k| k.contains(&a.to_string())));
    assert!(keys.iter().any(|k| k.contains(&b.to_string())));

    let answer_a = run.speak(&user(text, a)).await;
    let answer_b = run.speak(&user(text, b)).await;
    assert_eq!(answer_a.status, 200);
    assert_eq!(answer_b.status, 200);
    let key_a = answer_a.json()["object_key"].as_str().unwrap().to_owned();
    let key_b = answer_b.json()["object_key"].as_str().unwrap().to_owned();
    assert!(key_a.contains(&a.to_string()) && !key_a.contains(&b.to_string()));
    assert!(key_b.contains(&b.to_string()) && !key_b.contains(&a.to_string()));
    assert_ne!(answer_a.json()["audio_id"], answer_b.json()["audio_id"]);

    let shared = system("A sentence the system wrote.");
    job_id(&run.speak(&shared).await);
    run.run().await;
    let again = run.speak(&shared).await;
    assert_eq!(again.status, 200);
    assert!(
        again.json()["object_key"]
            .as_str()
            .unwrap()
            .contains(&Uuid::nil().to_string())
    );
    assert_eq!(run.rows().await, 3);
    let other_service = run.call("learning", &shared).await;
    assert_eq!(other_service.status, 200);
    assert_eq!(other_service.json()["audio_id"], again.json()["audio_id"]);
}

#[tokio::test]
async fn f03_r04_failed_voice_falls_back_to_the_default() {
    let run = Speech4::new(ScriptedTts::default().failing(UK, refused())).await;
    let body = json!({"unit": "word", "text": "harbour", "owner": "system", "voice_id": UK});
    let id = job_id(&run.speak(&body).await);
    run.run().await;
    assert_eq!(run.api.state_of(id).await, "succeeded");
    let output = result_of(&run.api, id).await["output"].clone();
    assert_eq!(output["voice_id"], DEFAULT_VOICE);
    assert_eq!(output["requested_voice_id"], UK);
    assert_eq!(output["fallback"], true);
    assert_eq!(run.engine.calls(), vec![UK, DEFAULT_VOICE]);

    let again = job_id(&run.speak(&body).await);
    assert_ne!(again, id);
    run.run().await;
    let second = result_of(&run.api, again).await["output"].clone();
    assert_eq!(second["fallback"], true);
    assert_eq!(second["audio_id"], output["audio_id"]);
    assert_eq!(run.engine.calls(), vec![UK, DEFAULT_VOICE, UK]);
    assert_eq!(run.rows().await, 1);
}

#[tokio::test]
async fn f03_r04_unknown_voice_uses_the_default_without_error() {
    let run = Speech4::new(ScriptedTts::default()).await;
    let nope = json!({"unit": "word", "text": "harbour", "owner": "system", "voice_id": "nope"});
    let id = job_id(&run.speak(&nope).await);
    run.run().await;
    let output = result_of(&run.api, id).await["output"].clone();
    assert_eq!(output["voice_id"], DEFAULT_VOICE);
    assert_eq!(output["requested_voice_id"], "nope");
    assert_eq!(output["fallback"], true);
    assert_eq!(run.engine.calls(), vec![DEFAULT_VOICE]);

    let shown = run.speak(&nope).await;
    assert_eq!(shown.status, 200);
    assert_eq!(shown.json()["fallback"], true);
    let plain = run
        .speak(&json!({"unit": "word", "text": "harbour", "owner": "system"}))
        .await;
    assert_eq!(plain.status, 200);
    assert_eq!(plain.json()["fallback"], false);
    assert_eq!(plain.json()["requested_voice_id"], DEFAULT_VOICE);
    assert_eq!(run.engine.call_count(), 1);
}

#[tokio::test]
async fn f03_r04_default_voice_failing_too_is_an_error_and_retries() {
    let engine = ScriptedTts::default()
        .failing(UK, transient())
        .failing(DEFAULT_VOICE, transient())
        .failing("fake-au-1", transient());
    let run = Speech4::new(engine).await;
    let id = job_id(&run.speak(&system("It will not work.")).await);
    run.run().await;
    assert_eq!(run.api.state_of(id).await, "failed");
    assert_eq!(
        run.api.code_of(id).await.as_deref(),
        Some("PROVIDER_UNAVAILABLE")
    );
    assert_eq!(run.engine.call_count(), 3);
    assert_eq!(run.rows().await, 0);
    assert!(run.store.keys().is_empty());

    let asked_uk = json!({"unit": "word", "text": "harbour", "owner": "system", "voice_id": UK});
    let by_uk = job_id(&run.speak(&asked_uk).await);
    run.run().await;
    assert_eq!(run.api.state_of(by_uk).await, "failed");
    assert_eq!(
        run.engine.call_count(),
        6,
        "a transient error is retried, not replaced"
    );

    let both_refused = Speech4::new(
        ScriptedTts::default()
            .failing(UK, refused())
            .failing(DEFAULT_VOICE, refused()),
    )
    .await;
    let id = job_id(&both_refused.speak(&asked_uk).await);
    both_refused.run().await;
    assert_eq!(both_refused.api.state_of(id).await, "failed");
    assert_eq!(
        both_refused.api.code_of(id).await.as_deref(),
        Some("PROVIDER_REJECTED")
    );
    assert_eq!(both_refused.api.retryable_of(id).await, Some(false));
    assert_eq!(both_refused.engine.calls(), vec![UK, DEFAULT_VOICE]);
}

#[tokio::test]
async fn f03_r04_text_rules() {
    let run = Speech4::new(ScriptedTts::default()).await;
    let who = Uuid::now_v7();
    let word = |text: &str| json!({"unit": "word", "text": text, "owner": "system"});
    let long_word = "a".repeat(41);
    let long_sentence = "a".repeat(501);
    let cases: Vec<(Value, (&str, &str))> = vec![
        (system(""), ("text", "TEXT_EMPTY")),
        (system("   "), ("text", "TEXT_EMPTY")),
        (word(&long_word), ("text", "TEXT_TOO_LONG")),
        (word("two words"), ("text", "TEXT_INVALID")),
        (system(&long_sentence), ("text", "TEXT_TOO_LONG")),
        (system("bell\u{7}"), ("text", "TEXT_INVALID")),
        (
            json!({"unit": "sentence", "text": "x", "owner": "user"}),
            ("user_id", "REQUIRED"),
        ),
        (
            json!({"unit": "sentence", "text": "x", "owner": "system", "user_id": who}),
            ("user_id", "NOT_ALLOWED"),
        ),
        (
            json!({"unit": "paragraph", "text": "x", "owner": "system"}),
            ("unit", "UNIT_INVALID"),
        ),
        (
            json!({"unit": "word", "text": "x", "owner": "system", "mood": 1}),
            ("mood", "UNKNOWN_FIELD"),
        ),
    ];
    for (body, (field, code)) in cases {
        let reply = run.speak(&body).await;
        assert!(
            errors(&reply).contains(&(field.to_owned(), code.to_owned())),
            "{body}: {}",
            reply.text()
        );
    }
    assert_eq!(run.jobs().await, 0);

    let spaced = system("  Hello   world ");
    job_id(&run.speak(&spaced).await);
    run.run().await;
    let tidy = run.speak(&system("Hello world")).await;
    assert_eq!(tidy.status, 200, "{}", tidy.text());
    let again = run.speak(&spaced).await;
    assert_eq!(again.json()["audio_id"], tidy.json()["audio_id"]);
    assert_eq!(run.rows().await, 1);
}

#[tokio::test]
async fn f03_r04_no_text_is_stored_or_logged_after_the_job() {
    let (logs, _guard) = capture_logs();
    let run = Speech4::new(ScriptedTts::default()).await;
    let who = Uuid::now_v7();
    let text = "UNIQUEWORDS about a zebra at the harbour.";
    let id = job_id(&run.speak(&user(text, who)).await);
    run.run().await;
    let result = result_of(&run.api, id).await;

    let row: Value = sqlx::query_scalar("SELECT row_to_json(t) FROM tts_audio t")
        .fetch_one(&run.api.db.pool)
        .await
        .unwrap();
    let sha = text_sha256(text);
    assert_eq!(row["text_sha256"], sha.as_str());
    assert_eq!(row["char_count"], text.chars().count());
    assert_eq!(row["owner_user_id"], who.to_string());
    let everything = format!(
        "{row}{result}{}{}",
        everything_stored(&run.api).await,
        logs.text()
    );
    for word in ["UNIQUEWORDS", "zebra", "harbour"] {
        assert!(!everything.contains(word), "{word}");
    }
    let key = row["object_key"].as_str().unwrap();
    assert_eq!(key, format!("tts/{who}/{DEFAULT_VOICE}/{sha}.wav"));
    assert_eq!(run.store.keys(), vec![key.to_owned()]);
}

#[tokio::test]
async fn f03_r04_audio_object_is_a_valid_wav_of_the_reported_length() {
    let run = Speech4::new(ScriptedTts::default()).await;
    let id = job_id(&run.speak(&system("Please write your name.")).await);
    run.run().await;
    let output = result_of(&run.api, id).await["output"].clone();
    let bytes = run
        .store
        .contents(output["object_key"].as_str().unwrap())
        .unwrap();
    assert_eq!(output["content_type"], "audio/wav");
    let reported = output["duration_ms"].as_u64().unwrap();
    let measured = wav_duration_ms(&bytes).unwrap();
    assert!(measured.abs_diff(reported) <= 1, "{measured} vs {reported}");
    assert_eq!(&bytes[..4], b"RIFF");

    let good = || Speech {
        bytes: vec![0; 2000],
        content_type: "audio/wav".to_owned(),
        duration_ms: 500,
    };
    let bad = vec![
        Speech {
            bytes: Vec::new(),
            ..good()
        },
        Speech {
            bytes: vec![0; 6 * 1_048_576],
            ..good()
        },
        Speech {
            content_type: "audio/ogg".to_owned(),
            ..good()
        },
        Speech {
            duration_ms: 0,
            ..good()
        },
    ];
    let broken = Speech4::new(ScriptedTts::new(bad.into_iter().map(Ok).collect())).await;
    for (index, _) in (0..4).enumerate() {
        let id = job_id(
            &broken
                .speak(&system(&format!("Sentence number {index}.")))
                .await,
        );
        broken.run().await;
        assert_eq!(broken.api.state_of(id).await, "failed", "{index}");
        assert_eq!(
            broken.api.code_of(id).await.as_deref(),
            Some("PROVIDER_BAD_REPLY")
        );
        assert_eq!(broken.api.retryable_of(id).await, Some(false));
    }
    assert_eq!(broken.rows().await, 0);
    assert!(broken.store.keys().is_empty());
    assert_eq!(broken.engine.call_count(), 4);
}

#[tokio::test]
async fn f03_r04_voices_call_lists_the_profile_voices_with_a_code_label() {
    let api = Api::new().await;
    let me = Caller::new();
    let reply = api
        .send(api.as_user(support::get("/api/v1/voices"), me))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let items = reply.json()["items"].as_array().unwrap().clone();
    let ids: Vec<&str> = items.iter().map(|v| v["id"].as_str().unwrap()).collect();
    assert_eq!(ids, vec!["fake-uk-1", "fake-us-1", "fake-au-1"]);
    for voice in &items {
        assert_eq!(voice["label"], "AI_VOICE");
        let mut keys: Vec<&str> = voice
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["accent", "id", "label", "name"]);
    }
    let text = reply.text().to_lowercase();
    assert!(!text.contains("provider") && !text.contains("model") && !text.contains("price"));
    assert_eq!(
        reply
            .headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    assert_eq!(api.send(support::get("/api/v1/voices")).await.status, 401);
    let as_service = api
        .send(api.as_service(support::get("/api/v1/voices"), "content"))
        .await;
    assert_eq!(as_service.status, 401);
}

#[test]
fn f03_r04_profile_rules() {
    let file = |params: &str, provider: &str| {
        format!(
            r#"{{"profiles": [{{"task": "tts.synthesize", "version": 1, "provider": "{provider}",
            "model": "m", "prompt_version": 1, "params": {params}}}]}}"#
        )
    };
    let voice =
        |id: &str, accent: &str| format!(r#"{{"id": "{id}", "name": "N", "accent": "{accent}"}}"#);
    let ok = format!(
        r#"{{"default_voice": "a", "voices": [{}, {}]}}"#,
        voice("a", "british"),
        voice("b", "other")
    );
    assert!(Profiles::from_json(&file(&ok, "fake")).is_ok());

    let many: Vec<String> = (0..13).map(|n| voice(&format!("v{n}"), "other")).collect();
    let cases = [
        (
            format!(
                r#"{{"default_voice": "a", "voices": [{}, {}]}}"#,
                voice("a", "other"),
                voice("a", "other")
            ),
            "fake",
            "params.voices",
        ),
        (
            format!(
                r#"{{"default_voice": "v0", "voices": [{}]}}"#,
                many.join(",")
            ),
            "fake",
            "params.voices",
        ),
        (
            format!(
                r#"{{"default_voice": "a", "voices": [{}]}}"#,
                voice("a", "martian")
            ),
            "fake",
            "params.voices",
        ),
        (
            format!(
                r#"{{"default_voice": "zzz", "voices": [{}]}}"#,
                voice("a", "other")
            ),
            "fake",
            "params.default_voice",
        ),
        (ok.clone(), "elevenlabs", "provider"),
        (ok.clone(), "claude", "provider"),
        ("{}".to_owned(), "fake", "params.voices"),
    ];
    for (params, provider, field) in cases {
        let message = Profiles::from_json(&file(&params, provider))
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("tts.synthesize") && message.contains(field),
            "{field}: {message}"
        );
    }
}

#[tokio::test]
async fn f03_r04_internal_call_needs_a_service_token() {
    let run = Speech4::new(ScriptedTts::default()).await;
    let body = system("Nobody may ask this.");
    let bare = run
        .api
        .send(post("/internal/v1/tts").fresh_key().json(&body))
        .await;
    assert_eq!(bare.status, 401);
    let by_user = run
        .api
        .send(run.api.as_user(
            post("/internal/v1/tts").fresh_key().json(&body),
            Caller::new(),
        ))
        .await;
    assert_eq!(by_user.status, 401);
    let by_gateway = run.call("gateway", &body).await;
    assert_eq!(by_gateway.status, 403);
    let no_key = run
        .api
        .send(
            run.api
                .as_service(post("/internal/v1/tts").json(&body), "content"),
        )
        .await;
    assert_eq!(no_key.status, 400);
    assert_eq!(run.jobs().await, 0);
}

#[tokio::test]
async fn f03_r04_the_same_key_with_another_body_is_a_conflict() {
    let run = Speech4::new(ScriptedTts::default()).await;
    let key = Uuid::now_v7();
    let send = |body: Value| {
        run.api.send(
            run.api
                .as_service(post("/internal/v1/tts").key(key).json(&body), "content"),
        )
    };
    let first = send(system("One sentence.")).await;
    let replay = send(system("One sentence.")).await;
    assert_eq!(job_id(&first), job_id(&replay));
    let other = send(system("Another sentence.")).await;
    assert_eq!(other.status, 409);
    assert_eq!(other.code(), "IDEMPOTENCY_MISMATCH");
}

#[tokio::test]
async fn f03_r04_contract_and_routes_agree() {
    let contract = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/api/openapi/ai-media.yaml"),
    )
    .unwrap();
    let paths = ai_media::api::route_paths();
    assert!(paths.contains(&"/internal/v1/tts") && paths.contains(&"/api/v1/voices"));
    for path in paths {
        if path == "/ready" {
            continue;
        }
        let in_contract = contract
            .lines()
            .any(|line| line.trim_end() == format!("  {path}:"));
        assert!(in_contract, "{path} is not in the contract");
    }
    for path in ["/internal/v1/tts", "/api/v1/voices"] {
        let declared = contract
            .lines()
            .any(|line| line.trim_end() == format!("  {path}:"));
        assert!(declared, "{path}");
    }
}

fn accented(text: &str, accent: &str) -> Value {
    json!({"unit": "sentence", "text": text, "owner": "system", "accent": accent})
}

#[tokio::test]
async fn f07_r06_tts_accent_picks_the_voice() {
    let run = Speech4::new(ScriptedTts::default()).await;
    let body = accented("The museum opens at nine.", "british");
    let id = job_id(&run.speak(&body).await);
    run.run().await;
    let made = result_of(&run.api, id).await["output"].clone();
    assert_eq!(made["voice_id"], UK);
    assert_eq!(made["requested_voice_id"], UK);
    assert_eq!(made["fallback"], false);

    let again = run.speak(&body).await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(again.json()["audio_id"], made["audio_id"]);
    let mut by_voice = system("The museum opens at nine.");
    by_voice["voice_id"] = json!(UK);
    assert_eq!(
        run.speak(&by_voice).await.json()["audio_id"],
        made["audio_id"]
    );
    assert_eq!(run.engine.call_count(), 1);
    assert_eq!(run.jobs().await, 1);
}

#[tokio::test]
async fn f07_r06_tts_accent_is_checked() {
    let run = Speech4::new(ScriptedTts::default()).await;
    let mut profile = Profiles::built_in().active(KIND).unwrap();
    profile.version = 2;
    profile.params = json!({"default_voice": "a", "voices": [
        {"id": "a", "name": "A", "accent": "american"}]})
    .as_object()
    .unwrap()
    .clone();
    run.api.activate(profile).await;

    let missing = run.speak(&accented("Hello", "british")).await;
    assert_eq!(
        errors(&missing),
        vec![("accent".to_owned(), "NO_VOICE".to_owned())]
    );
    let mut both = accented("Hello", "american");
    both["voice_id"] = json!("a");
    for body in [
        both,
        accented("Hello", "other"),
        accented("Hello", "martian"),
        json!({"unit": "word", "text": "x", "owner": "system", "accent": 1}),
    ] {
        let reply = run.speak(&body).await;
        assert_eq!(
            errors(&reply),
            vec![("accent".to_owned(), "INVALID".to_owned())],
            "{body}"
        );
    }
    assert_eq!(run.jobs().await, 0);
}
