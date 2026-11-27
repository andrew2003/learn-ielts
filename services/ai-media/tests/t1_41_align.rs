#![cfg(test)]

mod support;

use std::sync::Arc;
use std::time::Instant;

use ai_media::adapters::AdapterSet;
use ai_media::adapters::fake::ScriptedLlm;
use ai_media::adapters::object_store::MemoryStore;
use ai_media::domain::tokens::tokenize;
use ai_media::domain::transcript::{Transcript, Word};
use ai_media::handlers::align::{self, AlignHandler};
use ai_media::handlers::transcript::TranscriptHandler;
use ai_media::worker::Registry;
use serde_json::{Value, json};
use support::Api;
use support::files::{result_of, run_all, submit};
use uuid::Uuid;

const SLOT_MS: u64 = 350;

struct Setup {
    api: Api,
    store: Arc<MemoryStore>,
    user: Uuid,
    import: Uuid,
}

impl Setup {
    async fn new() -> Self {
        Self {
            api: Api::new().await,
            store: Arc::new(MemoryStore::new()),
            user: Uuid::now_v7(),
            import: Uuid::now_v7(),
        }
    }

    fn key(&self) -> String {
        format!("imports/{}/{}/stt/part2.json", self.user, self.import)
    }

    fn put(&self, words: &[Word], duration_ms: u64) {
        let file = Transcript {
            language: "en".to_owned(),
            duration_ms,
            words: words.to_vec(),
            provider: "fake".to_owned(),
            model: "fake".to_owned(),
        };
        self.store
            .insert(&self.key(), serde_json::to_vec(&file).unwrap());
    }

    fn input(&self, texts: &[String]) -> Value {
        json!({"import_id": self.import, "part": 2, "words_key": self.key(),
            "sentences": texts.iter().enumerate().map(|(i, t)| json!({"seq": i + 1, "text": t})).collect::<Vec<_>>()})
    }

    async fn run_input(&self, input: Value) -> (Uuid, Arc<ScriptedLlm>) {
        let llm = Arc::new(ScriptedLlm::new(vec![]));
        let id = submit(&self.api, align::KIND, Some(self.user), input).await;
        let registry = Registry::new()
            .with(align::KIND, Arc::new(AlignHandler::new(self.store.clone())))
            .with(
                "import.transcript",
                Arc::new(TranscriptHandler::new(
                    self.store.clone(),
                    Arc::new(AdapterSet::fake().with_llm(llm.clone())),
                )),
            );
        run_all(&self.api, registry).await;
        (id, llm)
    }

    async fn align(&self, texts: &[String]) -> Value {
        let (id, _) = self.run_input(self.input(texts)).await;
        assert_eq!(self.api.state_of(id).await, "succeeded");
        result_of(&self.api, id).await
    }
}

fn word(text: &str, start: u64, end: u64) -> Word {
    Word {
        text: text.to_owned(),
        start_ms: start,
        end_ms: end,
        confidence: 0.9,
    }
}

fn fixture_sentences() -> Vec<String> {
    let path = format!(
        "{}/../../tests/fixtures/ielts-ai-test-1/transcripts.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let value: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    value["parts"][1]["sentences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["text"].as_str().unwrap().to_owned())
        .collect()
}

/// The spoken form of each sentence, one word per token, and the true start of each sentence.
fn speak(spoken: &[String]) -> (Vec<Word>, Vec<u64>) {
    let mut words = Vec::new();
    let mut starts = Vec::new();
    let mut slot = 0u64;
    for text in spoken {
        starts.push(slot * SLOT_MS);
        for token in tokenize(text) {
            words.push(word(&token, slot * SLOT_MS, (slot + 1) * SLOT_MS));
            slot += 1;
        }
    }
    (words, starts)
}

fn rows(result: &Value) -> Vec<Value> {
    result["output"]["sentences"].as_array().unwrap().clone()
}

#[tokio::test]
async fn f01_r27_perfect_words_give_times_within_one_word() {
    let setup = Setup::new().await;
    let book = fixture_sentences();
    let (words, starts) = speak(&book);
    setup.put(&words, words.len() as u64 * SLOT_MS);
    let result = setup.align(&book).await;
    assert_eq!(result["schema"], "alignment@1");
    assert_eq!(result["output"]["part"], 2);
    for (index, row) in rows(&result).iter().enumerate() {
        let start = row["start_ms"].as_u64().unwrap();
        assert!(start.abs_diff(starts[index]) <= SLOT_MS, "sentence {index}");
        assert!(row["match_ratio"].as_f64().unwrap() >= 0.95);
        assert_eq!(row["low_match"], false);
        assert_eq!(row["seq"], index + 1);
    }
    assert_eq!(result["warnings"], json!([]));
}

#[tokio::test]
async fn f01_r07_fillers_numbers_and_dropped_words_still_match() {
    let setup = Setup::new().await;
    let mut book = fixture_sentences();
    let mut spoken = book.clone();
    book[4] = "The talk starts at 7.30 and 12 stalls open.".to_owned();
    spoken[4] = "The talk starts at seven thirty and twelve stalls open.".to_owned();
    // Words in the stream: one slot per token, an `um` slot before every 15th token, and about
    // 8 % of the tokens never heard.
    let mut words = Vec::new();
    let mut starts = Vec::new();
    let (mut slot, mut count) = (0u64, 0usize);
    for text in &spoken {
        starts.push(slot * SLOT_MS);
        for token in tokenize(text) {
            count += 1;
            if count % 15 == 0 {
                words.push(word("um", slot * SLOT_MS, (slot + 1) * SLOT_MS));
                slot += 1;
            }
            if count % 12 != 5 {
                words.push(word(&token, slot * SLOT_MS, (slot + 1) * SLOT_MS));
            }
            slot += 1;
        }
    }
    setup.put(&words, slot * SLOT_MS);
    let result = setup.align(&book).await;
    for (index, row) in rows(&result).iter().enumerate() {
        let start = row["start_ms"].as_u64().unwrap();
        assert!(
            start.abs_diff(starts[index]) <= 1500,
            "sentence {index}: {start}"
        );
        assert_eq!(row["low_match"], false, "sentence {index}");
    }
}

#[tokio::test]
async fn f01_r27_a_slipped_sentence_is_flagged_and_the_text_is_not_touched() {
    let setup = Setup::new().await;
    let book = fixture_sentences();
    let mut spoken = book.clone();
    spoken[6] = tokenize(&book[6])
        .iter()
        .enumerate()
        .map(|(i, _)| format!("zq{}", "x".repeat(i + 1)))
        .collect::<Vec<_>>()
        .join(" ");
    spoken[6] = spoken[6].replace('q', "k");
    let (words, _) = speak(&spoken);
    setup.put(&words, words.len() as u64 * SLOT_MS);
    let result = setup.align(&book).await;
    let list = rows(&result);
    for (index, row) in list.iter().enumerate() {
        assert_eq!(row["low_match"], index == 6, "sentence {index}");
    }
    assert_eq!(
        result["warnings"],
        json!([{"path": "sentences[6]", "code": "LOW_MATCH"}])
    );
    let (before, after) = (list[5]["start_ms"].as_u64(), list[7]["start_ms"].as_u64());
    let slipped = list[6]["start_ms"].as_u64();
    assert!(slipped >= before && slipped <= after);
    assert!(list[6]["end_ms"].as_u64() <= after);
    let text = result["output"].to_string();
    for sentence in &book {
        assert!(!text.contains(&sentence[..12]));
    }
    fn strings(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::String(text) => found.push(text.clone()),
            Value::Array(list) => list.iter().for_each(|v| strings(v, found)),
            Value::Object(map) => map.values().for_each(|v| strings(v, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    strings(&result["output"], &mut found);
    assert!(found.is_empty(), "{found:?}");
}

#[tokio::test]
async fn f01_r27_times_never_go_back_and_stay_inside_the_audio() {
    let setup = Setup::new().await;
    let book = fixture_sentences();
    let mut spoken = book.clone();
    spoken.swap(3, 4);
    let (words, _) = speak(&spoken);
    let duration = words.len() as u64 * SLOT_MS / 2;
    setup.put(&words, duration);
    let result = setup.align(&book).await;
    let mut previous = 0;
    for row in rows(&result) {
        let (start, end) = (
            row["start_ms"].as_u64().unwrap(),
            row["end_ms"].as_u64().unwrap(),
        );
        assert!(start >= previous);
        assert!(end >= start);
        assert!(end <= duration && start <= duration);
        previous = start;
    }
}

#[tokio::test]
async fn f01_r27_no_words_flags_every_sentence() {
    let setup = Setup::new().await;
    setup.put(&[], 60_000);
    let book = fixture_sentences();
    let result = setup.align(&book).await;
    for row in rows(&result) {
        assert_eq!(row["low_match"], true);
        assert_eq!(row["match_ratio"], 0.0);
    }
    assert_eq!(result["warnings"].as_array().unwrap().len(), book.len());
}

#[tokio::test]
async fn f01_r27_bad_input_is_refused() {
    let setup = Setup::new().await;
    let book = fixture_sentences();
    let (words, _) = speak(&book);
    setup.put(&words, 60_000);
    let base = setup.input(&book);
    let with = |name: &str, value: Value| {
        let mut input = base.clone();
        input[name] = value;
        input
    };
    let other_user = format!("imports/{}/{}/stt/part2.json", Uuid::now_v7(), setup.import);
    let other_import = format!("imports/{}/{}/stt/part2.json", setup.user, Uuid::now_v7());
    let missing = format!("imports/{}/{}/stt/part9.json", setup.user, setup.import);
    let not_json = format!("imports/{}/{}/stt/bad.json", setup.user, setup.import);
    let wrong_shape = format!("imports/{}/{}/stt/shape.json", setup.user, setup.import);
    let unsorted = format!("imports/{}/{}/stt/unsorted.json", setup.user, setup.import);
    setup.store.insert(&other_user, b"{}".to_vec());
    setup.store.insert(&other_import, b"{}".to_vec());
    setup.store.insert(&not_json, b"not json".to_vec());
    setup.store.insert(&wrong_shape, b"{\"words\": 3}".to_vec());
    let back = Transcript {
        language: "en".to_owned(),
        duration_ms: 9000,
        words: vec![word("b", 500, 600), word("a", 100, 200)],
        provider: "x".to_owned(),
        model: "x".to_owned(),
    };
    setup
        .store
        .insert(&unsorted, serde_json::to_vec(&back).unwrap());
    let sentence = |seq: u32| json!({"seq": seq, "text": "Hello there."});
    let many: Vec<Value> = (1..=601).map(sentence).collect();
    let cases = vec![
        with("words_key", json!(other_user)),
        with("words_key", json!(other_import)),
        with("words_key", json!(missing)),
        with("words_key", json!(not_json)),
        with("words_key", json!(wrong_shape)),
        with("words_key", json!(unsorted)),
        with("part", json!(5)),
        with("part", json!(0)),
        with("sentences", json!([sentence(2), sentence(2)])),
        with("sentences", json!([sentence(3), sentence(1)])),
        with("sentences", json!([])),
        with("sentences", json!(many)),
        with("sentences", json!([{"seq": 1, "text": "a".repeat(1501)}])),
    ];
    for input in cases {
        let (id, _) = setup.run_input(input).await;
        assert_eq!(setup.api.state_of(id).await, "failed");
        assert_eq!(
            setup.api.code_of(id).await.as_deref(),
            Some("INPUT_INVALID")
        );
    }
    let id = submit(&setup.api, align::KIND, None, base.clone()).await;
    run_all(
        &setup.api,
        Registry::new().with(
            align::KIND,
            Arc::new(AlignHandler::new(setup.store.clone())),
        ),
    )
    .await;
    assert_eq!(
        setup.api.code_of(id).await.as_deref(),
        Some("INPUT_INVALID")
    );

    let big = format!("imports/{}/{}/stt/big.json", setup.user, setup.import);
    setup.store.insert(&big, vec![b' '; 8 * 1_048_576 + 1]);
    let (id, _) = setup.run_input(with("words_key", json!(big))).await;
    assert_eq!(
        setup.api.code_of(id).await.as_deref(),
        Some("INPUT_TOO_LARGE")
    );

    let crowded: Vec<Word> = (0..30_001).map(|i| word("go", i, i + 1)).collect();
    setup.put(&crowded, 40_000);
    let (id, _) = setup.run_input(base.clone()).await;
    assert_eq!(
        setup.api.code_of(id).await.as_deref(),
        Some("INPUT_TOO_LARGE")
    );

    setup.put(&words, 60_000);
    let long: Vec<Value> = (1..=600)
        .map(|seq| json!({"seq": seq, "text": "go ".repeat(21)}))
        .collect();
    let (id, _) = setup.run_input(with("sentences", json!(long))).await;
    assert_eq!(
        setup.api.code_of(id).await.as_deref(),
        Some("INPUT_TOO_LARGE")
    );
}

#[tokio::test]
async fn f01_r27_a_large_input_finishes_in_time() {
    let setup = Setup::new().await;
    // 150 sentences of 20 words (3000 tokens); the speech has 1000 extra words (4000 tokens).
    let mut state = 12345u64;
    let mut make = |n: usize| -> String {
        (0..n)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let mut bits = state >> 33;
                (0..3)
                    .map(|_| {
                        let letter = char::from(b'a' + u8::try_from(bits % 26).unwrap());
                        bits /= 26;
                        letter
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let book: Vec<String> = (0..150).map(|_| make(20)).collect();
    let mut spoken = book.join(" ");
    spoken.push(' ');
    spoken.push_str(&make(1000));
    let tokens: Vec<String> = tokenize(&spoken);
    assert!(tokens.len() >= 3900, "{}", tokens.len());
    let words: Vec<Word> = tokens
        .iter()
        .enumerate()
        .map(|(i, t)| word(t, i as u64 * 100, i as u64 * 100 + 90))
        .collect();
    setup.put(&words, words.len() as u64 * 100);
    let started = Instant::now();
    let result = setup.align(&book).await;
    let elapsed = started.elapsed();
    println!(
        "align of 3000 book and {} speech tokens: {elapsed:?}",
        tokens.len()
    );
    assert!(elapsed.as_secs() < 10, "{elapsed:?}");
    assert_eq!(rows(&result).len(), 150);
}

#[tokio::test]
async fn f01_r27_align_makes_no_model_call() {
    let setup = Setup::new().await;
    let book = fixture_sentences();
    let (words, _) = speak(&book);
    setup.put(&words, 60_000);
    let (id, llm) = setup.run_input(setup.input(&book)).await;
    assert_eq!(llm.calls(), 0);
    let result = result_of(&setup.api, id).await;
    assert_eq!(result["meta"]["provider"], "local");
    assert_eq!(result["meta"]["model"], "align");
    assert_eq!(result["meta"]["calls"], 0);
    assert!(result["meta"]["prompt_version"].is_null());
    let profiles: i64 = setup
        .api
        .db
        .count("SELECT count(*) FROM jobs WHERE profile IS NOT NULL")
        .await;
    assert_eq!(profiles, 0);
    assert_eq!(setup.store.puts(), Vec::<String>::new());
    assert_eq!(setup.store.reads(), vec![setup.key()]);
}
