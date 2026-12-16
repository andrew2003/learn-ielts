//! The two job kinds the import flow added to ai-media: `stt.words` and `import.page_roles`.
#![cfg(test)]

mod support;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ai_media::adapters::AdapterSet;
use ai_media::adapters::fake::ScriptedLlm;
use ai_media::adapters::llm::LlmPart;
use ai_media::adapters::object_store::MemoryStore;
use ai_media::adapters::stt::{ScriptedStt, SttEngine};
use ai_media::config::Config;
use ai_media::domain::codes::{JobCode, ProviderError};
use ai_media::domain::prompts::{DATA_RULES, PAGE_PROMPTS};
use ai_media::domain::transcript::{Transcript, Word};
use ai_media::handlers::page_roles::{self, PageRolesHandler};
use ai_media::handlers::stt_words::{self, SttWordsHandler};
use ai_media::lanes;
use ai_media::worker::Registry;
use serde_json::{Value, json};
use support::Api;
use support::files::{result_of, run_all, submit, with_text_layers};
use uuid::Uuid;

struct Setup {
    api: Api,
    store: Arc<MemoryStore>,
    user: Uuid,
    import: Uuid,
    tmp: std::path::PathBuf,
}

impl Setup {
    async fn new() -> Self {
        let tmp = std::env::temp_dir().join(format!("stt-test-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&tmp).unwrap();
        Self {
            api: Api::new().await,
            store: Arc::new(MemoryStore::new()),
            user: Uuid::now_v7(),
            import: Uuid::now_v7(),
            tmp,
        }
    }

    fn audio_key(&self) -> String {
        format!("uploads/{}/{}", self.user, Uuid::now_v7())
    }

    fn put_audio(&self) -> String {
        let key = self.audio_key();
        self.store.insert(&key, vec![1, 2, 3, 4]);
        key
    }

    fn stt_registry(&self, engine: Arc<dyn SttEngine>) -> Registry {
        Registry::new().with(
            stt_words::KIND,
            Arc::new(SttWordsHandler::new(
                self.store.clone(),
                Arc::new(AdapterSet::fake().with_stt(engine)),
                self.tmp.clone(),
            )),
        )
    }

    fn stt_input(&self, part: u32, key: &str) -> Value {
        json!({"import_id": self.import, "part": part, "file_id": Uuid::now_v7(), "source_key": key})
    }

    fn leftovers(&self) -> usize {
        std::fs::read_dir(&self.tmp).unwrap().count()
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.tmp);
    }
}

fn words() -> Transcript {
    Transcript {
        language: "en".to_owned(),
        duration_ms: 5_000,
        words: vec![
            Word {
                text: "hello".to_owned(),
                start_ms: 0,
                end_ms: 400,
                confidence: 0.9,
            },
            Word {
                text: "SECRETWORD".to_owned(),
                start_ms: 500,
                end_ms: 900,
                confidence: 0.8,
            },
        ],
        provider: "fake".to_owned(),
        model: "medium.en".to_owned(),
    }
}

#[tokio::test]
async fn f01_r07_stt_words_writes_the_words_file_and_returns_counts_only() {
    let setup = Setup::new().await;
    let key = setup.put_audio();
    let engine = Arc::new(ScriptedStt::new(vec![Ok(words())]));
    let id = submit(
        &setup.api,
        stt_words::KIND,
        Some(setup.user),
        setup.stt_input(2, &key),
    )
    .await;
    run_all(&setup.api, setup.stt_registry(engine)).await;
    assert_eq!(setup.api.state_of(id).await, "succeeded");
    let result = result_of(&setup.api, id).await;
    assert_eq!(result["schema"], "stt_words@1");
    let words_key = format!("imports/{}/{}/stt/part2.json", setup.user, setup.import);
    assert_eq!(
        result["output"],
        json!({"part": 2, "language": "en", "duration_ms": 5000, "word_count": 2, "words_key": words_key})
    );
    assert!(!result.to_string().contains("SECRETWORD"));
    let stored: Transcript =
        serde_json::from_slice(&setup.store.contents(&words_key).unwrap()).unwrap();
    assert_eq!(stored.words.len(), 2);
    assert_eq!(setup.leftovers(), 0, "the private audio copy is removed");
    assert_eq!(setup.store.puts(), vec![words_key]);
}

#[tokio::test]
async fn f01_r07_stt_words_bad_input_is_refused_before_any_read() {
    let setup = Setup::new().await;
    let own = setup.put_audio();
    let other = format!("uploads/{}/{}", Uuid::now_v7(), Uuid::now_v7());
    setup.store.insert(&other, vec![1]);
    let cases = [
        (None, setup.stt_input(1, &own)),
        (Some(setup.user), setup.stt_input(5, &own)),
        (Some(setup.user), setup.stt_input(0, &own)),
        (Some(setup.user), setup.stt_input(1, &other)),
        (
            Some(setup.user),
            setup.stt_input(1, &format!("uploads/{}/../x", setup.user)),
        ),
        (Some(setup.user), json!({"part": 1})),
    ];
    let mut ids = Vec::new();
    for (user, input) in cases {
        ids.push(submit(&setup.api, stt_words::KIND, user, input).await);
    }
    let engine = Arc::new(ScriptedStt::new(vec![]));
    run_all(&setup.api, setup.stt_registry(engine)).await;
    for id in ids {
        assert_eq!(setup.api.state_of(id).await, "failed");
        assert_eq!(
            setup.api.code_of(id).await.as_deref(),
            Some("INPUT_INVALID")
        );
        assert_eq!(setup.api.retryable_of(id).await, Some(false));
    }
    assert!(setup.store.reads().is_empty());
}

#[tokio::test]
async fn f01_r09_stt_words_missing_or_oversize_audio() {
    let setup = Setup::new().await;
    let missing = submit(
        &setup.api,
        stt_words::KIND,
        Some(setup.user),
        setup.stt_input(1, &setup.audio_key()),
    )
    .await;
    let big_key = setup.put_audio();
    setup.store.lie_about_size(&big_key, 300 * 1_048_576);
    let big = submit(
        &setup.api,
        stt_words::KIND,
        Some(setup.user),
        setup.stt_input(1, &big_key),
    )
    .await;
    let ok_key = setup.put_audio();
    let failing = submit(
        &setup.api,
        stt_words::KIND,
        Some(setup.user),
        setup.stt_input(3, &ok_key),
    )
    .await;
    let engine = Arc::new(ScriptedStt::new(vec![
        Err(ProviderError::retryable(JobCode::SttFailed)),
        Err(ProviderError::retryable(JobCode::SttFailed)),
        Err(ProviderError::retryable(JobCode::SttFailed)),
    ]));
    run_all(&setup.api, setup.stt_registry(engine)).await;
    assert_eq!(
        setup.api.code_of(missing).await.as_deref(),
        Some("AUDIO_NOT_FOUND")
    );
    assert_eq!(setup.api.retryable_of(missing).await, Some(false));
    assert_eq!(
        setup.api.code_of(big).await.as_deref(),
        Some("INPUT_TOO_LARGE")
    );
    assert_eq!(
        setup.api.code_of(failing).await.as_deref(),
        Some("STT_FAILED")
    );
    assert_eq!(setup.api.retryable_of(failing).await, Some(true));
    assert_eq!(setup.leftovers(), 0);
    assert!(setup.store.puts().is_empty());
}

#[test]
fn f14_r11_general_lane_lease_covers_stt_timeout() {
    let pairs = |extra: &[(&str, &str)]| {
        let mut map: HashMap<String, String> = extra
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        map.insert(
            "DATABASE_URL".to_owned(),
            "postgres://ai_media:x@127.0.0.1/db".to_owned(),
        );
        Config::from_lookup(&move |name| map.get(name).cloned()).unwrap()
    };
    let config = pairs(&[("STT_TIMEOUT_SECS", "900"), ("JOB_LEASE_SECS", "600")]);
    assert!(lanes::general_worker_settings(&config).lease >= Duration::from_secs(1020));
    let long = pairs(&[("STT_TIMEOUT_SECS", "60"), ("JOB_LEASE_SECS", "600")]);
    assert_eq!(
        lanes::general_worker_settings(&long).lease,
        Duration::from_secs(600)
    );
}

struct Pages {
    setup: Setup,
}

impl Pages {
    async fn new() -> Self {
        Self {
            setup: Setup::new().await,
        }
    }

    fn key(&self, page: u32) -> String {
        format!(
            "imports/{}/{}/file/p{page:03}.jpg",
            self.setup.user, self.setup.import
        )
    }

    fn put(&self, count: u32) {
        for page in 1..=count {
            self.setup
                .store
                .insert(&self.key(page), vec![0xff, 0xd8, 0xff, page as u8]);
        }
    }

    fn input(&self, pages: &[u32]) -> Value {
        json!({
            "import_id": self.setup.import,
            "pages": pages.iter().map(|p| json!({"pdf_page": p, "image_key": self.key(*p)})).collect::<Vec<_>>(),
        })
    }

    async fn run(&self, input: Value, replies: Vec<&str>) -> (Uuid, Arc<ScriptedLlm>) {
        let llm = Arc::new(ScriptedLlm::new(
            replies.into_iter().map(|r| Ok(r.to_owned())).collect(),
        ));
        let registry = Registry::new().with(
            page_roles::KIND,
            Arc::new(PageRolesHandler::new(
                self.setup.store.clone(),
                Arc::new(AdapterSet::fake().with_llm(llm.clone())),
            )),
        );
        let id = submit(
            &self.setup.api,
            page_roles::KIND,
            Some(self.setup.user),
            input,
        )
        .await;
        run_all(&self.setup.api, registry).await;
        (id, llm)
    }
}

#[tokio::test]
async fn f01_r25_page_roles_reads_only_listed_pages() {
    let pages = Pages::new().await;
    pages.put(14);
    let reply = r#"{"pages": [{"index": 1, "role": "cover"}, {"index": 2, "role": "insert"},
        {"index": 3, "role": "listening_questions"}, {"index": 4, "role": "listening_answers"},
        {"index": 5, "role": "listening_transcript"}]}"#;
    let (id, llm) = pages.run(pages.input(&[3, 4, 5, 9, 12]), vec![reply]).await;
    assert_eq!(pages.setup.api.state_of(id).await, "succeeded");
    let expected: Vec<String> = [3, 4, 5, 9, 12].iter().map(|p| pages.key(*p)).collect();
    assert_eq!(pages.setup.store.reads(), with_text_layers(&expected));
    let request = &llm.requests()[0];
    let images = request
        .parts
        .iter()
        .filter(|part| matches!(part, LlmPart::Image { .. }))
        .count();
    assert_eq!(images, 5);
    assert!(
        request
            .parts
            .iter()
            .all(|part| matches!(part, LlmPart::Image { .. })),
        "no text part: no user id, name or key reaches the model"
    );
    let result = result_of(&pages.setup.api, id).await;
    assert_eq!(result["schema"], "page_roles@1");
    assert_eq!(
        result["output"]["pages"],
        json!([
            {"pdf_page": 3, "role": "cover"},
            {"pdf_page": 4, "role": "insert"},
            {"pdf_page": 5, "role": "listening_questions"},
            {"pdf_page": 9, "role": "listening_answers"},
            {"pdf_page": 12, "role": "listening_transcript"},
        ])
    );
    assert_eq!(result["warnings"], json!([]));
    let text = pages.setup.api.db.count("SELECT count(*) FROM jobs").await;
    assert_eq!(text, 1);
}

#[tokio::test]
async fn f01_r04_roles_prompt_v2_places_rps_pages() {
    let pages = Pages::new().await;
    pages.put(6);
    let reply = r#"{"pages": [{"index": 1, "role": "reading"}, {"index": 2, "role": "writing"},
        {"index": 3, "role": "speaking"}, {"index": 4, "role": "listening_questions"},
        {"index": 5, "role": "unknown"}, {"index": 6, "role": "cover"}]}"#;
    let (id, llm) = pages
        .run(pages.input(&[1, 2, 3, 4, 5, 6]), vec![reply])
        .await;
    let result = result_of(&pages.setup.api, id).await;
    assert_eq!(
        result["output"]["pages"],
        json!([
            {"pdf_page": 1, "role": "reading"},
            {"pdf_page": 2, "role": "writing"},
            {"pdf_page": 3, "role": "speaking"},
            {"pdf_page": 4, "role": "listening_questions"},
            {"pdf_page": 5, "role": "other"},
            {"pdf_page": 6, "role": "cover"},
        ])
    );
    assert_eq!(
        result["warnings"],
        json!([{"path": "pages[4].role", "code": "NEEDS_CHECK"}])
    );
    assert_eq!(result["meta"]["prompt_version"], 2);
    let system = &llm.requests()[0].system;
    assert!(system.contains("listening_transcript, reading, writing, speaking, other"));
}

#[tokio::test]
async fn f01_r26_page_roles_unknown_role_and_missing_page_become_other_with_needs_check() {
    let pages = Pages::new().await;
    pages.put(4);
    let reply = r#"{"pages": [{"index": 2, "role": "reading_questions"},
        {"index": 1, "role": "cover"}, {"index": 4, "role": "other"},
        {"index": 9, "role": "listening_answers"}]}"#;
    let (id, _) = pages.run(pages.input(&[1, 2, 3, 4]), vec![reply]).await;
    let result = result_of(&pages.setup.api, id).await;
    assert_eq!(
        result["output"]["pages"],
        json!([
            {"pdf_page": 1, "role": "cover"},
            {"pdf_page": 2, "role": "other"},
            {"pdf_page": 3, "role": "other"},
            {"pdf_page": 4, "role": "other"},
        ])
    );
    assert_eq!(
        result["warnings"],
        json!([
            {"path": "pages[1].role", "code": "NEEDS_CHECK"},
            {"path": "pages[2].role", "code": "NEEDS_CHECK"},
        ])
    );
}

#[tokio::test]
async fn f01_r26_page_roles_bad_shape_gives_null_output_with_needs_check() {
    let pages = Pages::new().await;
    pages.put(2);
    let (id, llm) = pages
        .run(
            pages.input(&[1, 2]),
            vec!["no json here", r#"{"pages": 7}"#],
        )
        .await;
    assert_eq!(llm.calls(), 2);
    let result = result_of(&pages.setup.api, id).await;
    assert_eq!(result["output"], Value::Null);
    assert_eq!(
        result["warnings"],
        json!([{"path": "", "code": "NEEDS_CHECK"}])
    );
}

#[tokio::test]
async fn f01_r25_page_roles_refuses_bad_input() {
    let pages = Pages::new().await;
    pages.put(14);
    let many: Vec<u32> = (1..=13).collect();
    let other_user = format!(
        "imports/{}/{}/f/p001.jpg",
        Uuid::now_v7(),
        pages.setup.import
    );
    let cases = vec![
        pages.input(&[]),
        pages.input(&many),
        pages.input(&[1, 1]),
        pages.input(&[0]),
        json!({"import_id": pages.setup.import, "pages": [{"pdf_page": 1, "image_key": other_user}]}),
        json!({"import_id": pages.setup.import, "pages": [{"pdf_page": 1, "image_key": pages.key(1).replace(".jpg", ".pdf")}]}),
    ];
    for input in cases {
        let (id, llm) = pages.run(input, vec![]).await;
        assert_eq!(
            pages.setup.api.code_of(id).await.as_deref(),
            Some("INPUT_INVALID")
        );
        assert_eq!(llm.calls(), 0);
    }
    assert!(pages.setup.store.reads().is_empty());
}

#[test]
fn f01_r29_page_roles_prompt_has_the_data_rules() {
    let row = PAGE_PROMPTS
        .iter()
        .find(|row| row.0 == page_roles::KIND)
        .expect("page roles has a prompt row");
    let prompt = (row.1)();
    assert!(prompt.ends_with(DATA_RULES));
    let lower = prompt.to_lowercase();
    for word in ["tool", "function_call", "browse"] {
        assert!(!lower.contains(word), "{word}");
    }
}
