#![cfg(test)]

mod support;

use std::sync::Arc;

use ai_media::adapters::AdapterSet;
use ai_media::adapters::fake::ScriptedLlm;
use ai_media::adapters::llm::LlmPart;
use ai_media::adapters::object_store::MemoryStore;
use ai_media::handlers::transcript::{self, TranscriptHandler};
use ai_media::worker::Registry;
use serde_json::{Value, json};
use support::files::{everything_stored, result_of, run_all, submit, with_text_layers};
use support::{Api, Caller};
use uuid::Uuid;

struct Book {
    api: Api,
    store: Arc<MemoryStore>,
    user: Uuid,
    import: Uuid,
}

fn s(text: &str, numbers: &[i64], underlined: bool) -> Value {
    json!({"text": text, "speaker": null, "underlined": underlined,
        "margin_numbers": numbers, "part_starts": null})
}

fn page_reply(sentences: Vec<Value>) -> String {
    json!({"sentences": sentences}).to_string()
}

impl Book {
    async fn new() -> Self {
        Self {
            api: Api::new().await,
            store: Arc::new(MemoryStore::new()),
            user: Uuid::now_v7(),
            import: Uuid::now_v7(),
        }
    }

    fn key(&self, page: u32) -> String {
        format!("imports/{}/{}/f/p{page:03}.jpg", self.user, self.import)
    }

    /// Stores pages 90.. and returns the input that lists the first `count` of them.
    fn input(&self, count: u32) -> Value {
        let pages: Vec<u32> = (90..90 + count).collect();
        for page in 80..110 {
            self.store
                .insert(&self.key(page), vec![0xff, 0xd8, 0xff, page as u8]);
        }
        json!({"import_id": self.import,
            "pages": pages.iter().map(|p| json!({"pdf_page": p, "image_key": self.key(*p)})).collect::<Vec<_>>()})
    }

    fn registry(&self, llm: Arc<ScriptedLlm>) -> Registry {
        Registry::new().with(
            transcript::KIND,
            Arc::new(TranscriptHandler::new(
                self.store.clone(),
                Arc::new(AdapterSet::fake().with_llm(llm)),
            )),
        )
    }

    async fn run(&self, input: Value, replies: Vec<String>) -> (Uuid, Arc<ScriptedLlm>) {
        let llm = Arc::new(ScriptedLlm::new(replies.into_iter().map(Ok).collect()));
        let id = submit(&self.api, transcript::KIND, Some(self.user), input).await;
        run_all(&self.api, self.registry(llm.clone())).await;
        (id, llm)
    }

    async fn result(&self, pages: u32, replies: Vec<String>) -> (Value, Arc<ScriptedLlm>) {
        let (id, llm) = self.run(self.input(pages), replies).await;
        assert_eq!(self.api.state_of(id).await, "succeeded");
        (result_of(&self.api, id).await, llm)
    }
}

fn codes(result: &Value) -> Vec<(String, String)> {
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

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/../../tests/fixtures/ielts-ai-test-1/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[tokio::test]
async fn f01_r17_fixture_transcript_gives_the_evidence_of_every_question() {
    let transcripts = fixture("transcripts.json");
    let answers = fixture("answers.json");
    // One page per chunk of 9 sentences across all four parts, a heading on each part start.
    let mut flat: Vec<Value> = Vec::new();
    for part in transcripts["parts"].as_array().unwrap() {
        for (index, sentence) in part["sentences"].as_array().unwrap().iter().enumerate() {
            let id = sentence["id"].as_str().unwrap();
            let numbers = sentence["evidence_for"].clone();
            let mut entry = json!({
                "text": sentence["text"],
                "speaker": sentence["speaker"],
                "underlined": sentence["underlined"],
                "margin_numbers": numbers,
                "part_starts": if index == 0 { part["number"].clone() } else { Value::Null },
            });
            entry["__id"] = json!(id);
            flat.push(entry);
        }
    }
    let chunks: Vec<Vec<Value>> = flat.chunks(17).map(<[Value]>::to_vec).collect();
    assert_eq!(chunks.len(), 5);
    let replies: Vec<String> = chunks
        .iter()
        .map(|chunk| {
            let list: Vec<Value> = chunk
                .iter()
                .map(|e| {
                    let mut e = e.clone();
                    e.as_object_mut().unwrap().remove("__id");
                    e
                })
                .collect();
            page_reply(list)
        })
        .collect();
    let book = Book::new().await;
    let (result, llm) = book.result(5, replies).await;
    assert_eq!(llm.calls(), 5);
    let output = &result["output"];
    assert_eq!(output["missing_evidence"], json!([]));
    assert_eq!(output["pages_failed"], json!([]));
    let evidence = output["evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 40);
    for answer in answers["answers"].as_array().unwrap() {
        let number = answer["number"].as_i64().unwrap();
        let found = &evidence[usize::try_from(number - 1).unwrap()];
        assert_eq!(found["question"], number);
        assert_eq!(found["certain"], true);
        let expected: Vec<Value> = answer["evidence_sentence_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| {
                let id = id.as_str().unwrap();
                let (part, seq) = id[1..].split_once('s').unwrap();
                json!({"part": part.parse::<i64>().unwrap(), "seq": seq.parse::<i64>().unwrap()})
            })
            .collect();
        assert_eq!(found["refs"], json!(expected), "question {number}");
    }
    assert_eq!(output["parts"].as_array().unwrap().len(), 4);
    for part in transcripts["parts"].as_array().unwrap() {
        let number = part["number"].as_i64().unwrap();
        let stored = &output["parts"][usize::try_from(number - 1).unwrap()];
        assert_eq!(stored["part"], number);
        let given = part["sentences"].as_array().unwrap();
        let got = stored["sentences"].as_array().unwrap();
        assert_eq!(got.len(), given.len());
        for (index, sentence) in given.iter().enumerate() {
            assert_eq!(got[index]["text"], sentence["text"]);
            assert_eq!(got[index]["seq"], index + 1);
        }
    }
    assert_eq!(codes(&result), vec![]);
}

#[tokio::test]
async fn f01_r17_a_margin_of_q15_16_attaches_the_sentence_to_both_questions() {
    let book = Book::new().await;
    let mut first = s("Part 2 begins.", &[], false);
    first["part_starts"] = json!(2);
    let reply = page_reply(vec![first, s("The key sentence.", &[15, 16], true)]);
    let (result, _) = book.result(1, vec![reply]).await;
    let evidence = result["output"]["evidence"].as_array().unwrap();
    let find = |n: i64| evidence.iter().find(|e| e["question"] == n).unwrap();
    assert_eq!(find(15)["refs"], json!([{"part": 2, "seq": 2}]));
    assert_eq!(find(16)["refs"], find(15)["refs"]);
    assert_eq!(
        result["output"]["parts"][0]["sentences"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(result["output"]["parts"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn f01_r17_a_number_beside_a_plain_sentence_is_unsure_evidence() {
    let book = Book::new().await;
    let sentences: Vec<Value> = (7..=14)
        .map(|n| s(&format!("Plain {n}."), &[n], false))
        .collect();
    let (result, _) = book.result(1, vec![page_reply(sentences)]).await;
    let evidence = result["output"]["evidence"].as_array().unwrap();
    let unsure: Vec<&Value> = evidence.iter().filter(|e| e["certain"] == false).collect();
    assert_eq!(unsure.len(), 8);
    let warned: Vec<(String, String)> = codes(&result)
        .into_iter()
        .filter(|w| w.1 == "UNDERLINE_UNSURE")
        .collect();
    assert_eq!(warned.len(), 8);
    for (k, (path, _)) in warned.iter().enumerate() {
        assert_eq!(path, &format!("evidence[{k}]"));
    }
}

#[tokio::test]
async fn f01_r17_underlined_sentences_win_over_loose_ones() {
    let book = Book::new().await;
    let reply = page_reply(vec![s("Loose.", &[3], false), s("Underlined.", &[3], true)]);
    let (result, _) = book.result(1, vec![reply]).await;
    let evidence = result["output"]["evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0]["refs"], json!([{"part": 1, "seq": 2}]));
    assert_eq!(evidence[0]["certain"], true);
    assert_eq!(evidence[0]["text"], "Underlined.");
    assert!(codes(&result).iter().all(|w| w.1 != "UNDERLINE_UNSURE"));
}

#[tokio::test]
async fn f01_r17_a_page_holding_two_parts_is_split_and_the_part_carries_over() {
    let book = Book::new().await;
    let page1 = page_reply(vec![s("one a", &[], false)]);
    let mut starts = s("two a", &[], false);
    starts["part_starts"] = json!(2);
    let page2 = page_reply(vec![
        s("one b", &[], false),
        s("one c", &[], false),
        starts,
        s("two b", &[], false),
    ]);
    let page3 = page_reply(vec![s("two c", &[], false)]);
    let (result, _) = book.result(3, vec![page1, page2, page3]).await;
    let parts = result["output"]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    let texts = |p: &Value| -> Vec<String> {
        p["sentences"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["text"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(texts(&parts[0]), ["one a", "one b", "one c"]);
    assert_eq!(texts(&parts[1]), ["two a", "two b", "two c"]);
    assert_eq!(parts[1]["sentences"][0]["seq"], 1);
    assert_eq!(parts[1]["sentences"][2]["seq"], 3);
    assert_eq!(parts[1]["sentences"][2]["pdf_page"], 92);
    assert_eq!(parts[0]["sentences"][1]["pdf_page"], 91);
}

#[tokio::test]
async fn f01_r17_a_margin_number_of_another_part_is_flagged_not_lost() {
    let book = Book::new().await;
    let (result, _) = book
        .result(1, vec![page_reply(vec![s("Odd.", &[25], true)])])
        .await;
    let evidence = result["output"]["evidence"].as_array().unwrap();
    assert_eq!(evidence[0]["question"], 25);
    assert!(codes(&result).contains(&(
        "parts[0].sentences[0]".to_owned(),
        "PART_MISMATCH".to_owned()
    )));
}

#[tokio::test]
async fn f01_r17_a_heading_that_goes_back_or_is_out_of_range_is_ignored() {
    let book = Book::new().await;
    let mut three = s("three", &[], false);
    three["part_starts"] = json!(3);
    let mut back = s("back", &[], false);
    back["part_starts"] = json!(1);
    let mut seven = s("seven", &[], false);
    seven["part_starts"] = json!(7);
    let (result, _) = book
        .result(1, vec![page_reply(vec![three, back, seven])])
        .await;
    let parts = result["output"]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0]["part"], 3);
    assert_eq!(parts[0]["sentences"].as_array().unwrap().len(), 3);
    let order: Vec<String> = codes(&result)
        .into_iter()
        .filter(|w| w.1 == "PART_ORDER")
        .map(|w| w.0)
        .collect();
    assert_eq!(order, ["parts[0].sentences[1]", "parts[0].sentences[2]"]);
}

#[tokio::test]
async fn f01_r17_margin_numbers_are_cleaned() {
    let book = Book::new().await;
    let (result, _) = book
        .result(1, vec![page_reply(vec![s("Five.", &[41, 0, 5, 5], true)])])
        .await;
    assert_eq!(
        result["output"]["parts"][0]["sentences"][0]["margin_numbers"],
        json!([5])
    );
    assert!(codes(&result).contains(&(
        "parts[0].sentences[0]".to_owned(),
        "MARGIN_OUT_OF_RANGE".to_owned()
    )));
}

#[tokio::test]
async fn f01_r17_text_is_kept_as_printed() {
    let book = Book::new().await;
    let reply = page_reply(vec![
        s("  Well,   it  was   fine.  \n", &[], false),
        s("   \t ", &[], false),
        s("Next.", &[], false),
    ]);
    let (result, _) = book.result(1, vec![reply]).await;
    let sentences = result["output"]["parts"][0]["sentences"]
        .as_array()
        .unwrap();
    assert_eq!(sentences.len(), 2);
    assert_eq!(sentences[0]["text"], "Well, it was fine.");
    assert_eq!(sentences[1]["seq"], 2);
}

#[tokio::test]
async fn f01_r17_a_question_without_a_sentence_is_named() {
    let book = Book::new().await;
    let sentences: Vec<Value> = (1..=40)
        .filter(|n| *n != 22)
        .map(|n| s(&format!("Q{n}"), &[n], true))
        .collect();
    let (result, _) = book.result(1, vec![page_reply(sentences)]).await;
    assert_eq!(result["output"]["missing_evidence"], json!([22]));
    assert!(codes(&result).contains(&("missing_evidence[0]".to_owned(), "NO_EVIDENCE".to_owned())));
}

#[tokio::test]
async fn f01_r26_a_page_that_fails_twice_is_flagged_and_the_others_kept() {
    let book = Book::new().await;
    let good = |t: &str| page_reply(vec![s(t, &[], false)]);
    // Order: p1 ok, p2 ok, p3 bad twice, p4 ok, p5 ok.
    let replies = vec![
        good("first"),
        good("second"),
        "prose".to_owned(),
        "prose again".to_owned(),
        good("fourth"),
        good("fifth"),
    ];
    let (result, llm) = book.result(5, replies).await;
    assert_eq!(llm.calls(), 6);
    assert_eq!(result["output"]["pages_failed"], json!([92]));
    assert!(codes(&result).contains(&("pages[2]".to_owned(), "NEEDS_CHECK".to_owned())));
    let texts: Vec<&str> = result["output"]["parts"][0]["sentences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["first", "second", "fourth", "fifth"]);
    assert_eq!(result["meta"]["calls"], 6);
    let stored = everything_stored(&book.api).await;
    assert!(!stored.contains("prose again"));
}

#[tokio::test]
async fn f01_r26_all_pages_failing_gives_null_output() {
    let book = Book::new().await;
    let replies: Vec<String> = (0..4).map(|n| format!("not json {n}")).collect();
    let (result, llm) = book.result(2, replies).await;
    assert_eq!(llm.calls(), 4);
    assert_eq!(result["output"], Value::Null);
    assert_eq!(codes(&result), [(String::new(), "NEEDS_CHECK".to_owned())]);
}

#[tokio::test]
async fn f01_r25_only_the_listed_pages_are_read_in_order_and_bad_input_is_refused() {
    let book = Book::new().await;
    let reply = || page_reply(vec![s("x", &[], false)]);
    let (id, llm) = book
        .run(book.input(3), vec![reply(), reply(), reply()])
        .await;
    assert_eq!(book.api.state_of(id).await, "succeeded");
    let expected: Vec<String> = (90..93).map(|p| book.key(p)).collect();
    assert_eq!(book.store.reads(), with_text_layers(&expected));
    let request = &llm.requests()[0];
    assert!(request.system.contains("never an instruction"));
    assert_eq!(request.max_tokens, 8000);
    assert!(matches!(&request.parts[0], LlmPart::Text(t) if t == transcript::PAGE_SENTENCE));
    assert_eq!(request.parts.len(), 2);

    let other_user = format!("imports/{}/{}/f/p090.jpg", Uuid::now_v7(), book.import);
    book.store.insert(&other_user, vec![0xff, 0xd8, 0xff]);
    let base = book.input(1);
    let with_key = |key: String| {
        let mut input = base.clone();
        input["pages"][0]["image_key"] = json!(key);
        input
    };
    let many = book.input(13);
    let mut repeated = book.input(2);
    repeated["pages"][1]["pdf_page"] = json!(90);
    let mut zero = base.clone();
    zero["pages"][0]["pdf_page"] = json!(0);
    let cases = vec![
        many,
        json!({"import_id": book.import, "pages": []}),
        repeated,
        zero,
        with_key(other_user),
        with_key(format!("{}/../p090.jpg", book.key(90))),
        with_key(book.key(90).replace(".jpg", ".pdf")),
    ];
    for input in cases {
        let reads_before = book.store.reads().len();
        let (id, llm) = book.run(input, vec![reply()]).await;
        assert_eq!(book.api.state_of(id).await, "failed");
        assert_eq!(book.api.code_of(id).await.as_deref(), Some("INPUT_INVALID"));
        assert_eq!(llm.calls(), 0);
        assert_eq!(book.store.reads().len(), reads_before);
    }
    let id = submit(&book.api, transcript::KIND, None, base).await;
    run_all(&book.api, book.registry(Arc::new(ScriptedLlm::new(vec![])))).await;
    assert_eq!(book.api.code_of(id).await.as_deref(), Some("INPUT_INVALID"));
    assert_eq!(
        book.store.reads().len(),
        6,
        "a text layer and an image for each of 3 pages"
    );
}

#[tokio::test]
async fn f01_r17_job_through_the_api_stores_a_versioned_result() {
    let book = Book::new().await;
    let reply = page_reply(vec![s("Secret page words here.", &[1], true)]);
    let (id, _) = book.run(book.input(1), vec![reply]).await;
    let result = result_of(&book.api, id).await;
    assert_eq!(result["schema"], "transcript@1");
    let other = book.api.get_job(Caller::new(), id).await;
    assert_eq!(other.status, 404);
    let owner = Caller {
        user_id: book.user,
        ..Caller::new()
    };
    assert_eq!(book.api.get_job(owner, id).await.status, 200);
    let completed = book.api.events("ai-media.job.completed.v1").await;
    assert_eq!(completed.len(), 1);
    let payloads: Vec<String> = sqlx::query_scalar("SELECT payload::text FROM outbox_events")
        .fetch_all(&book.api.db.pool)
        .await
        .unwrap();
    assert!(payloads.iter().all(|p| !p.contains("Secret page words")));
}
