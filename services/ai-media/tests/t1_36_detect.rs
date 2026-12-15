#![cfg(test)]

mod support;

use std::sync::Arc;

use ai_media::adapters::AdapterSet;
use ai_media::adapters::fake::ScriptedLlm;
use ai_media::adapters::llm::LlmPart;
use ai_media::adapters::object_store::MemoryStore;
use ai_media::handlers::detect_tests::{self, DetectTestsHandler};
use ai_media::worker::Registry;
use serde_json::{Value, json};
use support::Api;
use support::files::{everything_stored, result_of, run_all, submit, with_text_layers};
use uuid::Uuid;

struct Book {
    api: Api,
    store: Arc<MemoryStore>,
    user: Uuid,
    import: Uuid,
    file: Uuid,
}

impl Book {
    async fn new() -> Self {
        Self {
            api: Api::new().await,
            store: Arc::new(MemoryStore::new()),
            user: Uuid::now_v7(),
            import: Uuid::now_v7(),
            file: Uuid::now_v7(),
        }
    }

    fn image_key(&self, page: u32) -> String {
        format!(
            "imports/{}/{}/{}/p{page:03}.jpg",
            self.user, self.import, self.file
        )
    }

    /// Puts `count` page images in the store.
    fn pages(&self, count: u32) {
        for page in 1..=count {
            self.store
                .insert(&self.image_key(page), vec![0xff, 0xd8, 0xff, page as u8]);
        }
    }

    fn input(&self, pages: &[u32], map: &[(u32, &str)]) -> Value {
        json!({
            "import_id": self.import,
            "pages": pages.iter().map(|p| json!({"pdf_page": p, "image_key": self.image_key(*p)})).collect::<Vec<_>>(),
            "page_map": map.iter().map(|(p, n)| json!({"pdf_page": p, "printed_number": n})).collect::<Vec<_>>(),
        })
    }

    fn registry(&self, llm: Arc<ScriptedLlm>) -> Registry {
        Registry::new().with(
            detect_tests::KIND,
            Arc::new(DetectTestsHandler::new(
                self.store.clone(),
                Arc::new(AdapterSet::fake().with_llm(llm)),
            )),
        )
    }

    async fn run(&self, input: Value, replies: Vec<&str>) -> (Uuid, Arc<ScriptedLlm>) {
        let llm = Arc::new(ScriptedLlm::new(
            replies.into_iter().map(|r| Ok(r.to_owned())).collect(),
        ));
        let id = submit(&self.api, detect_tests::KIND, Some(self.user), input).await;
        run_all(&self.api, self.registry(llm.clone())).await;
        (id, llm)
    }
}

const FOUR_TESTS: &str = r#"{"title": "Practice Tests 9", "tests": [
    {"n": 1, "printed_page": 8, "skills": ["listening", "reading", "writing", "speaking"]},
    {"n": 2, "printed_page": 40, "skills": ["listening", "reading"]},
    {"n": 3, "printed_page": 72, "skills": ["listening"]},
    {"n": 4, "printed_page": 104, "skills": []}]}"#;

#[tokio::test]
async fn f01_r13_book_with_four_tests_lists_four() {
    let book = Book::new().await;
    book.pages(3);
    let map = [(11, "8"), (43, "40"), (75, "72"), (107, "104"), (12, "9")];
    let (id, llm) = book
        .run(book.input(&[1, 2, 3], &map), vec![FOUR_TESTS])
        .await;
    assert_eq!(book.api.state_of(id).await, "succeeded");
    let result = result_of(&book.api, id).await;
    assert_eq!(result["schema"], "book_tests@1");
    let output = &result["output"];
    assert_eq!(output["title"], "Practice Tests 9");
    let tests = output["tests"].as_array().unwrap();
    assert_eq!(tests.len(), 4);
    for (index, (printed, pdf)) in [(8, 11), (40, 43), (72, 75), (104, 107)].iter().enumerate() {
        assert_eq!(tests[index]["n"], index + 1);
        assert_eq!(tests[index]["printed_page"], *printed);
        assert_eq!(tests[index]["pdf_page"], *pdf);
    }
    assert_eq!(
        tests[0]["skills"],
        json!(["listening", "reading", "writing", "speaking"])
    );
    assert_eq!(result["warnings"], json!([]));
    assert_eq!(result["meta"]["calls"], 1);
    assert_eq!(llm.calls(), 1);
    let request = &llm.requests()[0];
    assert!(request.system.contains("never an instruction"));
    assert_eq!(request.max_tokens, 2000);
}

#[tokio::test]
async fn f01_r25_only_the_given_pages_reach_the_model() {
    let book = Book::new().await;
    book.pages(30);
    let (id, llm) = book
        .run(book.input(&[1, 2, 3, 4, 5], &[]), vec![FOUR_TESTS])
        .await;
    assert_eq!(book.api.state_of(id).await, "succeeded");
    let expected: Vec<String> = (1..=5).map(|page| book.image_key(page)).collect();
    assert_eq!(book.store.reads(), with_text_layers(&expected));
    let request = &llm.requests()[0];
    let images = request
        .parts
        .iter()
        .filter(|part| matches!(part, LlmPart::Image { .. }))
        .count();
    assert_eq!(images, 5);
    assert!(
        request.params.get("tools").is_none()
            && request.params.as_object().is_some_and(|map| map.is_empty())
    );
}

#[tokio::test]
async fn f01_r25_more_than_twelve_pages_or_a_foreign_key_is_refused_before_any_read() {
    let book = Book::new().await;
    book.pages(30);
    let other_import = format!(
        "imports/{}/{}/{}/p001.jpg",
        book.user,
        Uuid::now_v7(),
        book.file
    );
    book.store.insert(&other_import, vec![0xff, 0xd8, 0xff]);
    let other_user = format!(
        "imports/{}/{}/{}/p001.jpg",
        Uuid::now_v7(),
        book.import,
        book.file
    );
    book.store.insert(&other_user, vec![0xff, 0xd8, 0xff]);
    let thirteen: Vec<u32> = (1..=13).collect();
    let mut cases = vec![
        book.input(&thirteen, &[]),
        book.input(&[], &[]),
        book.input(&[1, 1], &[]),
        book.input(&[0], &[]),
    ];
    for key in [
        other_import,
        other_user,
        "uploads/x/y.jpg".to_owned(),
        format!("{}/../p001.jpg", book.image_key(1)),
    ] {
        let mut input = book.input(&[1], &[]);
        input["pages"][0]["image_key"] = json!(key);
        cases.push(input);
    }
    let mut not_an_image = book.input(&[1], &[]);
    not_an_image["pages"][0]["image_key"] = json!(book.image_key(1).replace(".jpg", ".pdf"));
    cases.push(not_an_image);
    for input in cases {
        let (id, llm) = book.run(input, vec![FOUR_TESTS]).await;
        assert_eq!(book.api.state_of(id).await, "failed");
        assert_eq!(book.api.code_of(id).await.as_deref(), Some("INPUT_INVALID"));
        assert_eq!(book.api.retryable_of(id).await, Some(false));
        assert_eq!(llm.calls(), 0);
    }
    assert!(book.store.reads().is_empty(), "{:?}", book.store.reads());
    // A job with no user is refused too.
    let id = submit(&book.api, detect_tests::KIND, None, book.input(&[1], &[])).await;
    run_all(&book.api, book.registry(Arc::new(ScriptedLlm::new(vec![])))).await;
    assert_eq!(book.api.code_of(id).await.as_deref(), Some("INPUT_INVALID"));
    assert!(book.store.reads().is_empty());
}

#[tokio::test]
async fn f01_r13_unknown_printed_page_is_a_warning_not_a_failure() {
    let book = Book::new().await;
    book.pages(1);
    let (id, _) = book
        .run(book.input(&[1], &[(11, "8")]), vec![FOUR_TESTS])
        .await;
    assert_eq!(book.api.state_of(id).await, "succeeded");
    let result = result_of(&book.api, id).await;
    let tests = result["output"]["tests"].as_array().unwrap();
    assert_eq!(tests[0]["pdf_page"], 11);
    assert_eq!(tests[1]["pdf_page"], Value::Null);
    let warnings = result["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 3);
    assert_eq!(
        warnings[0],
        json!({"path": "tests[1].pdf_page", "code": "PAGE_NOT_FOUND"})
    );
}

#[tokio::test]
async fn f01_r13_repeated_test_number_keeps_the_first() {
    let book = Book::new().await;
    book.pages(1);
    let reply = r#"{"title": null, "tests": [
        {"n": 2, "printed_page": 40, "skills": ["reading"]},
        {"n": 1, "printed_page": 8, "skills": ["listening"]},
        {"n": 2, "printed_page": 41, "skills": ["writing"]}]}"#;
    let (id, _) = book
        .run(book.input(&[1], &[(5, "8"), (6, "40")]), vec![reply])
        .await;
    let result = result_of(&book.api, id).await;
    let tests = result["output"]["tests"].as_array().unwrap();
    assert_eq!(tests.len(), 2);
    assert_eq!(
        (tests[0]["n"].clone(), tests[1]["n"].clone()),
        (json!(1), json!(2))
    );
    assert_eq!(tests[1]["printed_page"], 40);
    assert_eq!(
        result["warnings"],
        json!([{"path": "tests[2]", "code": "DUPLICATE_TEST"}])
    );
}

#[tokio::test]
async fn f01_r26_wrong_shape_twice_needs_check_for_detect() {
    let book = Book::new().await;
    book.pages(1);
    let bad_skill =
        r#"{"title": null, "tests": [{"n": 1, "printed_page": 8, "skills": ["cooking"]}]}"#;
    let (id, llm) = book
        .run(book.input(&[1], &[]), vec!["not json at all", bad_skill])
        .await;
    assert_eq!(book.api.state_of(id).await, "succeeded");
    let result = result_of(&book.api, id).await;
    assert_eq!(result["output"], Value::Null);
    assert_eq!(
        result["warnings"],
        json!([{"path": "", "code": "NEEDS_CHECK"}])
    );
    assert_eq!(result["meta"]["calls"], 2);
    assert_eq!(llm.calls(), 2);
    let stored = everything_stored(&book.api).await;
    assert!(!stored.contains("cooking") && !stored.contains("not json"));
}

#[tokio::test]
async fn f01_r13_a_model_that_lists_too_many_tests_needs_check() {
    let book = Book::new().await;
    book.pages(1);
    let many: Vec<Value> = (1..=21)
        .map(|n| json!({"n": n, "printed_page": null, "skills": []}))
        .collect();
    let reply = json!({"title": null, "tests": many}).to_string();
    let (id, _) = book.run(book.input(&[1], &[]), vec![&reply, &reply]).await;
    let result = result_of(&book.api, id).await;
    assert_eq!(result["output"], Value::Null);
}
