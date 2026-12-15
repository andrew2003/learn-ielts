#![cfg(test)]

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_media::adapters::AdapterSet;
use ai_media::adapters::fake::ScriptedLlm;
use ai_media::adapters::llm::LlmPart;
use ai_media::adapters::object_store::MemoryStore;
use ai_media::domain::answer_key::split_variants;
use ai_media::domain::listening::LISTENING_GROUP_TYPES;
use ai_media::handlers::recognize::{self, RecognizeHandler, page_sentence};
use ai_media::worker::Registry;
use serde_json::{Value, json};
use support::files::{result_of, run_all, submit, with_text_layers};
use support::listening::{fixture_answers, fixture_reply};
use support::{Api, Caller};
use uuid::Uuid;

struct Pages {
    api: Api,
    store: Arc<MemoryStore>,
    user: Uuid,
    import: Uuid,
    file: Uuid,
}

impl Pages {
    async fn new() -> Self {
        Self {
            api: Api::new().await,
            store: Arc::new(MemoryStore::new()),
            user: Uuid::now_v7(),
            import: Uuid::now_v7(),
            file: Uuid::now_v7(),
        }
    }

    fn key(&self, page: u32) -> String {
        format!(
            "imports/{}/{}/{}/p{page:03}.jpg",
            self.user, self.import, self.file
        )
    }

    fn store_pages(&self, pages: &[u32]) {
        for page in pages {
            self.store
                .insert(&self.key(*page), vec![0xff, 0xd8, 0xff, *page as u8]);
        }
    }

    fn refs(&self, pages: &[u32]) -> Vec<Value> {
        pages
            .iter()
            .map(|p| json!({"pdf_page": p, "image_key": self.key(*p)}))
            .collect()
    }

    /// Questions on pages 3..=8 and the key on page 112, all stored.
    fn input(&self, key_pages: &[u32]) -> Value {
        let questions = [3, 4, 5, 6, 7, 8];
        self.store_pages(&questions);
        self.store_pages(key_pages);
        json!({"import_id": self.import, "skill": "listening",
            "question_pages": self.refs(&questions), "answer_pages": self.refs(key_pages)})
    }

    fn registry(&self, llm: Arc<ScriptedLlm>) -> Registry {
        Registry::new().with(
            recognize::KIND,
            Arc::new(RecognizeHandler::new(
                self.store.clone(),
                Arc::new(AdapterSet::fake().with_llm(llm)),
            )),
        )
    }

    async fn run(&self, input: Value, replies: &[String]) -> (Uuid, Arc<ScriptedLlm>) {
        let llm = Arc::new(ScriptedLlm::new(
            replies.iter().map(|r| Ok(r.clone())).collect(),
        ));
        let id = submit(&self.api, recognize::KIND, Some(self.user), input).await;
        run_all(&self.api, self.registry(llm.clone())).await;
        (id, llm)
    }

    async fn output_of(&self, replies: &[String], key_pages: &[u32]) -> Value {
        let (id, _) = self.run(self.input(key_pages), replies).await;
        assert_eq!(self.api.state_of(id).await, "succeeded");
        result_of(&self.api, id).await
    }
}

fn one(reply: &Value) -> Vec<String> {
    vec![reply.to_string()]
}

fn warnings_of(result: &Value) -> Vec<(String, String)> {
    result["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            (
                w["path"].as_str().unwrap().to_owned(),
                w["code"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn has(result: &Value, path: &str, code: &str) -> bool {
    warnings_of(result).contains(&(path.to_owned(), code.to_owned()))
}

fn questions(result: &Value) -> Vec<Value> {
    result["output"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["questions"].as_array().unwrap().clone())
        .collect()
}

fn small_reply(answers: Value, either: Value) -> Value {
    json!({"groups": [{"type": "note_completion", "first_question": 1, "last_question": 4,
        "instruction": "Complete the notes. Write ONE WORD ONLY.", "shared_text": null, "options": null,
        "questions": (1..=4).map(|n| json!({"number": n, "prompt": format!("Item {n} ........"), "options": null})).collect::<Vec<_>>()}],
        "answers": answers, "either_order": either})
}

#[tokio::test]
async fn f01_r03_fixture_test_gives_40_questions_in_ten_groups() {
    let pages = Pages::new().await;
    let result = pages.output_of(&one(&fixture_reply()), &[112]).await;
    assert_eq!(result["schema"], "listening_section@1");
    let all = questions(&result);
    assert_eq!(all.len(), 40);
    let output = &result["output"];
    assert_eq!(output["missing_questions"], json!([]));
    let kinds: std::collections::BTreeSet<&str> = output["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["type"].as_str().unwrap())
        .collect();
    assert_eq!(kinds.len(), 10);
    assert!(kinds.iter().all(|k| LISTENING_GROUP_TYPES.contains(k)));
    let part = |n: i64| all.iter().find(|q| q["number"] == n).unwrap()["part"].clone();
    assert_eq!(
        (part(1), part(10), part(11), part(40)),
        (json!(1), json!(1), json!(2), json!(4))
    );
    assert!(!warnings_of(&result).iter().any(|w| w.1 == "NEEDS_CHECK"));
    assert!(!warnings_of(&result).iter().any(|w| w.1 == "NO_ANSWER"));
    let limit = &output["groups"][0]["questions"][0]["word_limit"];
    assert_eq!(limit, &json!({"words": 2, "numbers": 1}));
    assert_eq!(
        output["answer_groups"],
        json!([
            {"questions": [19, 20], "accepted_set": ["B", "E"], "order": "any"},
            {"questions": [39, 40], "accepted_set": ["jobs", "oxygen"], "order": "any"},
        ])
    );
    for (number, _, variants) in fixture_answers() {
        let q = all.iter().find(|q| q["number"] == number).unwrap();
        assert_eq!(q["answer"]["variants"], json!(variants), "Q{number}");
    }
}

#[tokio::test]
async fn f01_r03_a_missing_question_is_named() {
    let pages = Pages::new().await;
    let mut reply = fixture_reply();
    for group in reply["groups"].as_array_mut().unwrap() {
        group["questions"]
            .as_array_mut()
            .unwrap()
            .retain(|q| q["number"] != 37);
    }
    let result = pages.output_of(&one(&reply), &[112]).await;
    assert_eq!(result["output"]["missing_questions"], json!([37]));
    assert!(has(&result, "missing_questions[0]", "MISSING_QUESTION"));
    assert_eq!(questions(&result).len(), 39);
}

#[tokio::test]
async fn f01_r03_no_group_at_all_lists_all_forty_as_missing() {
    let pages = Pages::new().await;
    let reply = json!({"groups": [], "answers": [], "either_order": []});
    let result = pages.output_of(&one(&reply), &[]).await;
    assert_eq!(
        result["output"]["missing_questions"]
            .as_array()
            .unwrap()
            .len(),
        40
    );
    assert_eq!(result["warnings"].as_array().unwrap().len(), 40);
}

#[tokio::test]
async fn f01_r16_a_group_type_outside_the_list_needs_check() {
    let pages = Pages::new().await;
    let mut reply = fixture_reply();
    reply["groups"][2]["type"] = json!("crossword");
    let result = pages.output_of(&one(&reply), &[112]).await;
    assert_eq!(result["output"]["groups"][2]["type"], "unknown");
    assert!(has(&result, "groups[2].type", "NEEDS_CHECK"));
    assert_eq!(result["output"]["groups"][0]["type"], "form_completion");
    assert_eq!(questions(&result).len(), 40);
}

#[tokio::test]
async fn f01_r03_duplicate_and_out_of_range_questions_are_flagged() {
    let pages = Pages::new().await;
    let mut reply = small_reply(json!([]), json!([]));
    let extra = |n: i64| json!({"number": n, "prompt": "extra", "options": null});
    let list = reply["groups"][0]["questions"].as_array_mut().unwrap();
    list.extend([extra(4), extra(41), extra(0)]);
    let result = pages.output_of(&one(&reply), &[]).await;
    let kept: Vec<i64> = questions(&result)
        .iter()
        .map(|q| q["number"].as_i64().unwrap())
        .collect();
    assert_eq!(kept, [1, 2, 3, 4]);
    assert!(has(&result, "groups[0].questions[4]", "DUPLICATE_QUESTION"));
    assert!(has(
        &result,
        "groups[0].questions[5]",
        "QUESTION_OUT_OF_RANGE"
    ));
    assert!(has(
        &result,
        "groups[0].questions[6]",
        "QUESTION_OUT_OF_RANGE"
    ));
}

#[tokio::test]
async fn f01_r03_question_outside_its_group_range_is_flagged() {
    let pages = Pages::new().await;
    let mut reply = small_reply(json!([]), json!([]));
    reply["groups"][0]["questions"][3]["number"] = json!(12);
    let result = pages.output_of(&one(&reply), &[]).await;
    assert_eq!(questions(&result).len(), 4);
    assert!(has(&result, "groups[0].questions[3]", "NEEDS_CHECK"));
}

#[tokio::test]
async fn f01_r26_a_wrong_shape_twice_gives_needs_check() {
    let pages = Pages::new().await;
    let bad = json!({"groups": [{"type": "x"}]}).to_string();
    let (id, llm) = pages
        .run(pages.input(&[112]), &["not json".to_owned(), bad])
        .await;
    assert_eq!(pages.api.state_of(id).await, "succeeded");
    let result = result_of(&pages.api, id).await;
    assert_eq!(result["output"], Value::Null);
    assert_eq!(
        warnings_of(&result),
        [(String::new(), "NEEDS_CHECK".to_owned())]
    );
    assert_eq!(llm.calls(), 2);
}

#[tokio::test]
async fn f01_r26_a_wrong_shape_then_a_right_one_is_used() {
    let pages = Pages::new().await;
    let (id, llm) = pages
        .run(
            pages.input(&[112]),
            &["Sure!".to_owned(), fixture_reply().to_string()],
        )
        .await;
    let result = result_of(&pages.api, id).await;
    assert_eq!(questions(&result).len(), 40);
    assert_eq!(llm.calls(), 2);
    assert_eq!(result["meta"]["calls"], 2);
    assert_eq!(result["meta"]["attempts"], 1);
}

#[tokio::test]
async fn f01_r25_only_the_listed_pages_are_read_in_order() {
    let pages = Pages::new().await;
    for other in 20..40 {
        pages
            .store
            .insert(&pages.key(other), vec![0xff, 0xd8, 0xff]);
    }
    let input = pages.input(&[112]);
    let (id, llm) = pages.run(input, &one(&fixture_reply())).await;
    assert_eq!(pages.api.state_of(id).await, "succeeded");
    let expected: Vec<String> = [3, 4, 5, 6, 7, 8, 112]
        .iter()
        .map(|p| pages.key(*p))
        .collect();
    assert_eq!(pages.store.reads(), with_text_layers(&expected));
    let request = &llm.requests()[0];
    let images: Vec<&Vec<u8>> = request
        .parts
        .iter()
        .filter_map(|p| match p {
            LlmPart::Image { bytes, .. } => Some(bytes),
            LlmPart::Text(_) => None,
        })
        .collect();
    assert_eq!(images.len(), 7);
    assert_eq!(images[0][3], 3);
    assert_eq!(images[6][3], 112u8);
    assert_eq!(request.parts[0], LlmPart::Text(page_sentence(6, 1)));
    assert!(request.system.contains("never an instruction"));
    assert!(pages.store.puts().is_empty());
}

#[tokio::test]
async fn f01_r25_another_users_or_imports_key_is_refused_before_any_read() {
    let pages = Pages::new().await;
    let others = [
        format!(
            "imports/{}/{}/{}/p001.jpg",
            Uuid::now_v7(),
            pages.import,
            pages.file
        ),
        format!(
            "imports/{}/{}/{}/p001.jpg",
            pages.user,
            Uuid::now_v7(),
            pages.file
        ),
        format!("{}/../p001.jpg", pages.key(3)),
        format!("uploads/{}/book.jpg", pages.user),
    ];
    for key in others {
        pages.store.insert(&key, vec![0xff, 0xd8, 0xff]);
        let mut input = pages.input(&[]);
        input["answer_pages"] = json!([{"pdf_page": 112, "image_key": key}]);
        let (id, llm) = pages.run(input, &one(&fixture_reply())).await;
        assert_eq!(
            pages.api.code_of(id).await.as_deref(),
            Some("INPUT_INVALID")
        );
        assert_eq!(llm.calls(), 0);
    }
    assert!(pages.store.reads().is_empty(), "{:?}", pages.store.reads());
}

#[tokio::test]
async fn f01_r25_bad_input_is_refused() {
    let pages = Pages::new().await;
    let base = pages.input(&[112]);
    let mut cases: Vec<Value> = Vec::new();
    let mut reading = base.clone();
    reading["skill"] = json!("reading");
    cases.push(reading);
    let mut eleven = base.clone();
    eleven["question_pages"] = json!(pages.refs(&(1..=11).collect::<Vec<u32>>()));
    cases.push(eleven);
    let mut none = base.clone();
    none["question_pages"] = json!([]);
    cases.push(none);
    let mut five = base.clone();
    five["answer_pages"] = json!(pages.refs(&[100, 101, 102, 103, 104]));
    cases.push(five);
    let mut repeated = base.clone();
    repeated["answer_pages"] = json!(pages.refs(&[3]));
    cases.push(repeated);
    let mut zero = base.clone();
    zero["question_pages"][0]["pdf_page"] = json!(0);
    cases.push(zero);
    let mut pdf = base.clone();
    pdf["answer_pages"][0]["image_key"] = json!(pages.key(112).replace(".jpg", ".pdf"));
    cases.push(pdf);
    for input in cases {
        let (id, llm) = pages.run(input, &one(&fixture_reply())).await;
        assert_eq!(pages.api.state_of(id).await, "failed");
        assert_eq!(
            pages.api.code_of(id).await.as_deref(),
            Some("INPUT_INVALID")
        );
        assert_eq!(pages.api.retryable_of(id).await, Some(false));
        assert_eq!(llm.calls(), 0);
    }
    let no_user = submit(&pages.api, recognize::KIND, None, base).await;
    run_all(
        &pages.api,
        pages.registry(Arc::new(ScriptedLlm::new(vec![]))),
    )
    .await;
    assert_eq!(
        pages.api.code_of(no_user).await.as_deref(),
        Some("INPUT_INVALID")
    );
    assert!(pages.store.reads().is_empty());
}

#[tokio::test]
async fn f01_r03_without_answer_pages_no_answer_warning() {
    let pages = Pages::new().await;
    let mut reply = fixture_reply();
    reply["answers"] = json!([]);
    reply["either_order"] = json!([]);
    let result = pages.output_of(&one(&reply), &[]).await;
    assert!(questions(&result).iter().all(|q| q["answer"].is_null()));
    assert!(!warnings_of(&result).iter().any(|w| w.1 == "NO_ANSWER"));
    let with_key = pages.output_of(&one(&reply), &[112]).await;
    assert_eq!(
        warnings_of(&with_key)
            .iter()
            .filter(|w| w.1 == "NO_ANSWER")
            .count(),
        40
    );
}

#[tokio::test]
async fn f01_r03_job_through_the_api_stores_a_versioned_result() {
    let pages = Pages::new().await;
    let (id, _) = pages.run(pages.input(&[112]), &one(&fixture_reply())).await;
    let result = result_of(&pages.api, id).await;
    assert_eq!(result["schema"], "listening_section@1");
    assert_eq!(result["meta"]["provider"], "fake");
    let owner = Caller {
        user_id: pages.user,
        ..Caller::new()
    };
    assert_eq!(pages.api.get_job(owner, id).await.status, 200);
    assert_eq!(pages.api.get_job(Caller::new(), id).await.status, 404);
    let events = pages.api.events("ai-media.job.completed.v1").await;
    assert_eq!(events.len(), 1);
    let sent = pages.api.events("ai-media.job.completed.v1").await[0].to_string();
    assert!(!sent.contains("Surname") && !sent.contains("Fennimore"));
}

#[test]
fn f01_r18_variants_equal_the_fixture_for_all_40_answers() {
    let answers = fixture_answers();
    assert_eq!(answers.len(), 40);
    for (number, raw, variants) in answers {
        assert_eq!(split_variants(&raw), Ok(variants), "Q{number}");
    }
}

#[tokio::test]
async fn f01_r18_library_and_ten_give_two_variants_each() {
    let pages = Pages::new().await;
    let answers = json!([
        {"number": 1, "raw": "(the) library"}, {"number": 2, "raw": "10 / ten"},
        {"number": 3, "raw": "Fennimore"}, {"number": 4, "raw": "card"}]);
    let result = pages
        .output_of(&one(&small_reply(answers, json!([]))), &[112])
        .await;
    let all = questions(&result);
    assert_eq!(
        all[0]["answer"],
        json!({"raw": "(the) library", "variants": ["the library", "library"], "approve": true})
    );
    assert_eq!(all[1]["answer"]["variants"], json!(["10", "ten"]));
    assert_eq!(all[2]["answer"]["approve"], false);
    assert!(has(
        &result,
        "groups[0].questions[0].answer",
        "VARIANTS_TO_APPROVE"
    ));
    assert!(has(
        &result,
        "groups[0].questions[1].answer",
        "VARIANTS_TO_APPROVE"
    ));
    assert!(!has(
        &result,
        "groups[0].questions[2].answer",
        "VARIANTS_TO_APPROVE"
    ));
}

#[tokio::test]
async fn f01_r18_bad_answers_need_check_and_cannot_explode() {
    let pages = Pages::new().await;
    let many = (0..25)
        .map(|n| format!("w{n}"))
        .collect::<Vec<_>>()
        .join("/");
    let raws = [
        "(the library".to_owned(),
        "a)(b".to_owned(),
        "((x))".to_owned(),
        "a//b".to_owned(),
        "(a)(b)(c)(d)(e)x".to_owned(),
        many,
        "x".repeat(300),
    ];
    let mut reply = small_reply(json!([]), json!([]));
    let group = &mut reply["groups"][0];
    group["last_question"] = json!(7);
    group["questions"] = json!(
        (1..=7)
            .map(|n| json!({"number": n, "prompt": "p", "options": null}))
            .collect::<Vec<_>>()
    );
    reply["answers"] = json!(
        raws.iter()
            .enumerate()
            .map(|(i, r)| json!({"number": i + 1, "raw": r}))
            .collect::<Vec<_>>()
    );
    let started = Instant::now();
    let result = pages.output_of(&one(&reply), &[112]).await;
    assert!(started.elapsed() < Duration::from_secs(10));
    for (index, question) in questions(&result).iter().enumerate() {
        assert_eq!(question["answer"]["variants"], json!([]), "{index}");
        assert_eq!(question["answer"]["approve"], true);
        assert!(has(
            &result,
            &format!("groups[0].questions[{index}].answer"),
            "NEEDS_CHECK"
        ));
    }
}

#[tokio::test]
async fn f02_r11_either_order_pairs_become_a_group() {
    let pages = Pages::new().await;
    let result = pages.output_of(&one(&fixture_reply()), &[112]).await;
    let groups = &result["output"]["answer_groups"];
    assert_eq!(
        groups[0],
        json!({"questions": [19, 20], "accepted_set": ["B", "E"], "order": "any"})
    );
    assert_eq!(groups[1]["questions"], json!([39, 40]));
    let all = questions(&result);
    let q19 = all.iter().find(|q| q["number"] == 19).unwrap();
    assert_eq!(q19["answer"]["variants"], json!(["B"]));
}

#[tokio::test]
async fn f02_r11_a_broken_either_order_list_is_dropped() {
    let pages = Pages::new().await;
    let answers =
        json!([{"number": 1, "raw": "a"}, {"number": 2, "raw": "b"}, {"number": 3, "raw": "c"}]);
    let reply = small_reply(answers, json!([[1, 99], [1, 2], [2, 3], [3]]));
    let result = pages.output_of(&one(&reply), &[112]).await;
    assert_eq!(
        result["output"]["answer_groups"],
        json!([{"questions": [1, 2], "accepted_set": ["a", "b"], "order": "any"}])
    );
    for index in [0, 2, 3] {
        assert!(has(
            &result,
            &format!("either_order[{index}]"),
            "NEEDS_CHECK"
        ));
    }
    assert!(!has(&result, "either_order[1]", "NEEDS_CHECK"));
}
