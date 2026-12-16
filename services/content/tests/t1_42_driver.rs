//! The import driver with a scripted ai-media: what it asks for, what it does with the answers,
//! and what it never touches.
#![cfg(test)]

use crate::support;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use common::events::{Delivery, EventContext, Outcome as EventOutcome, handle_delivery};
use content::ai_media::fake::{Scripted, ScriptedAiMedia};
use content::ai_media::{JobResult, NewJob};
use content::driver::Driver;
use content::driver::events::{COMPLETED, CONSUMER, FAILED, JobEvents};
use serde_json::{Value, json};
use support::{Api, Caller, bytes_with_head, get, post, sha};
use uuid::Uuid;

const PAGES: i64 = 12;
const QR_PAGE: i64 = 4;
const JOB_WAIT: Duration = Duration::from_secs(3600);

fn path(id: &str, tail: &str) -> String {
    format!("/api/v1/imports/{id}{tail}")
}

/// What the scripted ai-media does besides the perfect run.
#[derive(Clone, Default)]
struct Script {
    /// Parts whose `stt.words` fails.
    stt_fails: Vec<i64>,
    /// The role of each page; the default is the fixture layout.
    roles: Option<fn(i64) -> &'static str>,
    ocr_null: bool,
    transcript_fails: bool,
    hang: bool,
    /// `certain` of the evidence of question 1.
    certain: bool,
    /// Questions the recognised section prints no answer for.
    unanswered: Vec<i64>,
    /// The page of the book that `import.page_split` could not turn upright.
    unsure_page: Option<i64>,
    /// `import.page_split` fails with this code (not retryable).
    split_fails: Option<&'static str>,
}

fn fixture_role(page: i64) -> &'static str {
    match page {
        1 => "cover",
        2 => "insert",
        3..=6 => "listening_questions",
        7 => "listening_answers",
        8 | 9 => "listening_transcript",
        _ => "other",
    }
}

fn page_split(unsure: Option<i64>) -> Value {
    let pages: Vec<Value> = (1..=PAGES)
        .map(|n| {
            let qr = if n == QR_PAGE {
                json!([{"x": 10, "y": 10, "w": 100, "h": 100}])
            } else {
                json!([])
            };
            json!({
                "n": n,
                "printed": if n > 2 { json!((n - 2).to_string()) } else { Value::Null },
                "number_source": if n > 2 { "read" } else { "none" },
                "rotation": 0,
                "rotation_unsure": unsure == Some(n),
                "has_text": true,
                "qr": qr,
                "clean": n == QR_PAGE,
            })
        })
        .collect();
    json!({"pages_total": PAGES, "scan": {"state": "clean", "engine": "builtin"}, "pages": pages})
}

/// 40 questions in four parts. Question 1 has a printed answer with a bracket.
fn ocr_output() -> Value {
    let answer = |raw: &str, variants: &[&str], approve: bool| json!({"raw": raw, "variants": variants, "approve": approve});
    let question = |number: i64, part: i64, answer: Value, limit: Value| {
        json!({"number": number, "part": part, "prompt": format!("Question {number} ......"),
            "options": null, "word_limit": limit, "answer": answer})
    };
    let mut groups = Vec::new();
    let first: Vec<Value> = (1..=6)
        .map(|n| {
            let a = if n == 1 {
                answer("(the) library", &["the library", "library"], true)
            } else {
                answer(&format!("a{n}"), &[&format!("a{n}")], false)
            };
            question(n, 1, a, json!({"words": 2, "numbers": 1}))
        })
        .collect();
    groups.push(
        json!({"position": 1, "part": 1, "type": "form_completion", "first_question": 1,
        "last_question": 6, "instruction": "Write NO MORE THAN TWO WORDS AND/OR A NUMBER",
        "shared_text": "FORM", "options": null, "questions": first}),
    );
    let second: Vec<Value> = (7..=10)
        .map(|n| {
            question(
                n,
                1,
                answer(&format!("a{n}"), &[&format!("a{n}")], false),
                json!({"words": 1, "numbers": 1}),
            )
        })
        .collect();
    groups.push(
        json!({"position": 2, "part": 1, "type": "note_completion", "first_question": 7,
        "last_question": 10, "instruction": "ONE WORD", "shared_text": null, "options": null,
        "questions": second}),
    );
    let third: Vec<Value> = (11..=20)
        .map(|n| question(n, 2, answer("B", &["B"], false), Value::Null))
        .collect();
    groups.push(json!({"position": 3, "part": 2, "type": "multiple_choice", "first_question": 11,
        "last_question": 20, "instruction": "Choose A, B or C", "shared_text": null,
        "options": [{"letter": "A", "text": "x"}, {"letter": "B", "text": "y"}], "questions": third}));
    let fourth: Vec<Value> = (21..=30)
        .map(|n| {
            question(
                n,
                3,
                answer(
                    if n == 21 { "B" } else { "E" },
                    &[if n == 21 { "B" } else { "E" }],
                    false,
                ),
                Value::Null,
            )
        })
        .collect();
    groups.push(
        json!({"position": 4, "part": 3, "type": "multiple_choice_many", "first_question": 21,
        "last_question": 30, "instruction": "Choose TWO", "shared_text": null, "options": null,
        "questions": fourth}),
    );
    let fifth: Vec<Value> = (31..=39)
        .map(|n| {
            question(
                n,
                4,
                answer(&format!("a{n}"), &[&format!("a{n}")], false),
                json!({"words": 1, "numbers": 0}),
            )
        })
        .collect();
    groups.push(
        json!({"position": 5, "part": 4, "type": "sentence_completion", "first_question": 31,
        "last_question": 39, "instruction": "ONE WORD", "shared_text": null, "options": null,
        "questions": fifth}),
    );
    groups.push(
        json!({"position": 6, "part": 4, "type": "unknown", "first_question": 40,
        "last_question": 40, "instruction": "?", "shared_text": null, "options": null,
        "questions": [question(40, 4, answer("z", &["z"], false), Value::Null)]}),
    );
    json!({
        "groups": groups,
        "answer_groups": [{"questions": [21, 22], "accepted_set": ["B", "E"], "order": "any"}],
        "missing_questions": []
    })
}

fn transcript_output(certain: bool) -> Value {
    let sentences = |part: i64| -> Vec<Value> {
        (1..=3)
            .map(|seq| {
                json!({"seq": seq, "speaker": "A", "text": format!("Part {part} sentence {seq}"),
                "underlined": seq == 2, "margin_numbers": [], "pdf_page": 8})
            })
            .collect()
    };
    json!({
        "parts": (1..=4).map(|part| json!({"part": part, "sentences": sentences(part)})).collect::<Vec<_>>(),
        "evidence": [
            {"question": 1, "refs": [{"part": 1, "seq": 2}], "text": "Part 1 sentence 2", "pdf_page": 8, "certain": certain},
            {"question": 11, "refs": [{"part": 2, "seq": 1}, {"part": 2, "seq": 3}], "text": "Part 2", "pdf_page": 9, "certain": true}
        ],
        "missing_evidence": [2],
        "pages_failed": []
    })
}

fn result(schema: &str, output: Value) -> Scripted {
    Scripted::Done(JobResult {
        schema: schema.to_owned(),
        output: Some(output),
        warnings: Vec::new(),
    })
}

fn respond(script: &Script, job: &NewJob) -> Scripted {
    if script.hang {
        return Scripted::Hang;
    }
    match job.kind.as_str() {
        "import.page_split" if script.split_fails.is_some() => Scripted::Failed {
            code: script.split_fails.unwrap_or_default().to_owned(),
            retryable: false,
        },
        "import.page_split" => result("page_split@1", page_split(script.unsure_page)),
        "import.page_roles" => {
            let role = script.roles.unwrap_or(fixture_role);
            let pages: Vec<Value> = job.input["pages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|page| {
                    let n = page["pdf_page"].as_i64().unwrap();
                    json!({"pdf_page": n, "role": role(n)})
                })
                .collect();
            result("page_roles@1", json!({"pages": pages}))
        }
        "import.detect_tests" => result(
            "book_tests@1",
            json!({"title": "Book", "tests": [
                {"n": 1, "printed_page": 1, "pdf_page": 3, "skills": ["listening"]},
                {"n": 2, "printed_page": null, "pdf_page": null, "skills": []}]}),
        ),
        "import.ocr" if script.ocr_null => Scripted::Done(JobResult {
            schema: "listening_section@1".to_owned(),
            output: None,
            warnings: vec![content::ai_media::ResultWarning {
                path: String::new(),
                code: "NEEDS_CHECK".to_owned(),
            }],
        }),
        "import.ocr" => {
            let mut output = ocr_output();
            for group in output["groups"].as_array_mut().unwrap() {
                for question in group["questions"].as_array_mut().unwrap() {
                    if script
                        .unanswered
                        .contains(&question["number"].as_i64().unwrap())
                    {
                        question["answer"] = Value::Null;
                    }
                }
            }
            result("listening_section@1", output)
        }
        "import.answer_suggest" => Scripted::Hang,
        "stt.words" => {
            let part = job.input["part"].as_i64().unwrap();
            if script.stt_fails.contains(&part) {
                return Scripted::Failed {
                    code: "STT_FAILED".to_owned(),
                    retryable: true,
                };
            }
            result(
                "stt_words@1",
                json!({"part": part, "language": "en", "duration_ms": 600_000, "word_count": 3,
                    "words_key": job.input["source_key"]}),
            )
        }
        "import.transcript" if script.transcript_fails => Scripted::Failed {
            code: "PROVIDER_UNAVAILABLE".to_owned(),
            retryable: true,
        },
        "import.transcript" => result("transcript@1", transcript_output(script.certain)),
        "import.align" => {
            let part = job.input["part"].as_i64().unwrap();
            let sentences: Vec<Value> = job.input["sentences"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| {
                    let seq = s["seq"].as_i64().unwrap();
                    json!({"seq": seq, "start_ms": seq * 1000, "end_ms": seq * 1000 + 900,
                        "match_ratio": 0.9, "low_match": false})
                })
                .collect();
            result(
                "alignment@1",
                json!({"part": part, "duration_ms": 600_000, "sentences": sentences}),
            )
        }
        "import.classify" => Scripted::Hang,
        other => panic!("unexpected kind {other}"),
    }
}

struct Flow {
    api: Api,
    owner: Caller,
    ai: Arc<ScriptedAiMedia>,
    driver: Driver,
    import: String,
    pdf: Uuid,
    audio: Vec<Uuid>,
    delivered: std::sync::Mutex<BTreeSet<Uuid>>,
}

impl Flow {
    async fn new(script: Script) -> Self {
        Self::with_kind(script, "test").await
    }

    async fn with_kind(script: Script, kind: &str) -> Self {
        Self::with_files(script, kind, ("pdf", "pdf"), &[]).await
    }

    /// `main` is the `(kind, extension)` of the book file; `extra` are more files of the import.
    async fn with_files(
        script: Script,
        kind: &str,
        main: (&str, &str),
        extra: &[(&str, &str)],
    ) -> Self {
        let api = Api::with_memory().await;
        let owner = Caller::new();
        let ai = Arc::new(ScriptedAiMedia::new(move |job| respond(&script, job)));
        let driver = Driver::new(
            api.db.pool.clone(),
            api.clock.clone(),
            api.state.ids.clone(),
            ai.clone(),
            JOB_WAIT,
        )
        .with_objects(api.state.objects.clone());
        let pdf = api
            .db
            .insert_file(
                owner.user_id,
                main.0,
                main.1,
                &format!("My Practice Test.{}", main.1),
                &sha(1),
            )
            .await;
        let mut audio = Vec::new();
        for part in 1..=4u8 {
            audio.push(
                api.db
                    .insert_file(
                        owner.user_id,
                        "audio",
                        "mp3",
                        &format!("t1_audio{part}.mp3"),
                        &sha(10 + part),
                    )
                    .await,
            );
        }
        let mut files = vec![pdf];
        for (number, (kind, extension)) in (30u8..).zip(extra) {
            files.push(
                api.db
                    .insert_file(
                        owner.user_id,
                        kind,
                        extension,
                        &format!("extra.{extension}"),
                        &sha(number),
                    )
                    .await,
            );
        }
        files.extend(audio.iter().copied());
        let reply = api.create_import(owner, kind, &files).await;
        assert_eq!(reply.status, 202, "{}", reply.text());
        let import = reply.json()["id"].as_str().unwrap().to_owned();
        Self {
            api,
            owner,
            ai,
            driver,
            import,
            pdf,
            audio,
            delivered: std::sync::Mutex::new(BTreeSet::new()),
        }
    }

    async fn confirm_audio(&self) {
        let items: Vec<Value> = self
            .audio
            .iter()
            .zip(1..)
            .map(|(file, part)| json!({"file_id": file, "test": 1, "part": part}))
            .collect();
        let reply = self
            .api
            .put_json(
                self.owner,
                &path(&self.import, "/audio-map"),
                &json!({"items": items}),
            )
            .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
    }

    async fn deliver(&self, subject: &str, payload: Value) -> EventOutcome {
        deliver(&self.api, subject, payload).await
    }

    /// Delivers the end event of every job the fake made and nobody heard of yet.
    async fn deliver_new(&self) -> bool {
        let mut moved = false;
        for (id, job) in self.ai.created() {
            if !self.delivered.lock().unwrap().insert(id) {
                continue;
            }
            let resource = json!({"type": "import", "id": job.resource_id});
            match self.ai.outcome_of(id).unwrap() {
                Scripted::Done(_) => {
                    let payload = json!({"job_id": id, "kind": job.kind, "requested_by": "content",
                        "resource": resource, "result_version": 1});
                    self.deliver(COMPLETED, payload).await;
                    moved = true;
                }
                Scripted::Failed { code, retryable } => {
                    let payload = json!({"job_id": id, "kind": job.kind, "code": code,
                        "retryable": retryable, "resource": resource});
                    self.deliver(FAILED, payload).await;
                    moved = true;
                }
                Scripted::Hang => {}
            }
        }
        moved
    }

    /// Drives and delivers until nothing moves.
    async fn pump(&self) {
        let mut idle = 0;
        for _ in 0..80 {
            self.driver.drive_once().await.unwrap();
            if self.deliver_new().await {
                idle = 0;
            } else {
                idle += 1;
                if idle >= 2 {
                    return;
                }
            }
        }
        panic!("the driver never settled");
    }

    async fn state(&self) -> Value {
        self.api.get_import(self.owner, &self.import).await.json()
    }

    async fn step(&self, name: &str) -> Value {
        self.state().await["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["name"] == name)
            .cloned()
            .unwrap_or_default()
    }

    async fn jobs_of(&self, kind: &str) -> Vec<NewJob> {
        self.ai
            .created()
            .into_iter()
            .map(|(_, job)| job)
            .filter(|job| job.kind == kind)
            .collect()
    }
}

async fn deliver(api: &Api, subject: &str, payload: Value) -> EventOutcome {
    let delivery = Delivery {
        subject: subject.to_owned(),
        headers: vec![
            ("Event-Id".to_owned(), Uuid::now_v7().to_string()),
            ("Occurred-At".to_owned(), "2027-01-15T08:00:00Z".to_owned()),
            ("Trace-Id".to_owned(), "trace".to_owned()),
            ("Schema-Version".to_owned(), "1".to_owned()),
        ],
        payload: serde_json::to_vec(&payload).unwrap(),
        delivery_count: 1,
    };
    handle_delivery(
        &api.db.pool,
        CONSUMER,
        &delivery,
        &JobEvents,
        &EventContext::default(),
    )
    .await
    .unwrap()
}

async fn finished(script: Script) -> Flow {
    let flow = Flow::new(script).await;
    flow.confirm_audio().await;
    flow.pump().await;
    flow
}

#[tokio::test]
async fn t1_42_whole_flow_reaches_preview_with_the_draft_filled_in() {
    let flow = finished(Script::default()).await;
    let state = flow.state().await;
    assert_eq!(state["state"], "preview", "{state}");
    assert_eq!(state["sections"]["listening"]["questions"], 40);
    for step in state["steps"].as_array().unwrap() {
        assert!(
            matches!(step["status"].as_str(), Some("done" | "skipped")),
            "{step}"
        );
    }
    let aligned = flow.step("aligned").await;
    assert_eq!(aligned["parts"].as_array().unwrap().len(), 4);
    let db = &flow.api.db;
    assert_eq!(db.count("SELECT count(*) FROM section_audio").await, 4);
    assert_eq!(
        db.count("SELECT count(*) FROM transcripts WHERE source = 'book'")
            .await,
        4
    );
    assert_eq!(db.count("SELECT count(*) FROM question_evidence").await, 2);
    let timed: i64 = db
        .count("SELECT count(*) FROM transcript_sentences WHERE start_ms IS NOT NULL")
        .await;
    assert_eq!(timed, 12);
}

#[tokio::test]
async fn f01_r03_driver_creates_one_job_per_pdf_and_saves_pages() {
    let flow = finished(Script::default()).await;
    assert_eq!(flow.jobs_of("import.page_split").await.len(), 1);
    let split = &flow.jobs_of("import.page_split").await[0];
    assert_eq!(split.user_id, flow.owner.user_id);
    assert_eq!(
        split.input["source_key"],
        format!("uploads/{}/{}", flow.owner.user_id, flow.pdf)
    );
    let db = &flow.api.db;
    assert_eq!(db.count("SELECT count(*) FROM import_pages").await, PAGES);
    assert_eq!(
        db.count("SELECT count(*) FROM import_pages WHERE clean_key IS NOT NULL AND has_qr")
            .await,
        1
    );
    assert_eq!(
        db.count("SELECT count(*) FROM import_pages WHERE printed_number IS NULL")
            .await,
        2
    );
    let (printed, clean): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT printed_number, clean_key FROM import_pages WHERE pdf_page = 4")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(printed.as_deref(), Some("2"));
    assert!(clean.unwrap().ends_with("p004c.png"));
    let scan: String = sqlx::query_scalar("SELECT scan_state FROM files WHERE id = $1")
        .bind(flow.pdf)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(scan, "clean");
    assert_eq!(flow.step("paged").await["status"], "done");
}

#[tokio::test]
async fn f01_r26_job_is_created_once_after_a_crash() {
    let flow = Flow::new(Script::default()).await;
    flow.driver.drive_once().await.unwrap();
    assert_eq!(flow.ai.created().len(), 1);
    sqlx::query("UPDATE import_jobs SET state = 'new', job_id = NULL")
        .execute(&flow.api.db.pool)
        .await
        .unwrap();
    flow.driver.drive_once().await.unwrap();
    let keys = flow.ai.asked_keys();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0], keys[1], "the same key asks for the same job");
    assert_eq!(flow.ai.created().len(), 1);
    assert_eq!(
        flow.api.db.count("SELECT count(*) FROM import_jobs").await,
        1
    );
    let (job_id,): (Option<Uuid>,) = sqlx::query_as("SELECT job_id FROM import_jobs")
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();
    assert_eq!(job_id, Some(flow.ai.created()[0].0));
}

#[tokio::test]
async fn f01_r26_duplicate_completed_event_changes_nothing() {
    let flow = Flow::new(Script::default()).await;
    flow.driver.drive_once().await.unwrap();
    let (id, job) = flow.ai.created().remove(0);
    let payload = json!({"job_id": id, "kind": job.kind, "requested_by": "content",
        "resource": {"type": "import", "id": job.resource_id}, "result_version": 1});
    let delivery = Delivery {
        subject: COMPLETED.to_owned(),
        headers: vec![
            ("Event-Id".to_owned(), Uuid::now_v7().to_string()),
            ("Occurred-At".to_owned(), "2027-01-15T08:00:00Z".to_owned()),
            ("Trace-Id".to_owned(), "t".to_owned()),
            ("Schema-Version".to_owned(), "1".to_owned()),
        ],
        payload: serde_json::to_vec(&payload).unwrap(),
        delivery_count: 1,
    };
    let context = EventContext::default();
    let send = || handle_delivery(&flow.api.db.pool, CONSUMER, &delivery, &JobEvents, &context);
    assert_eq!(send().await.unwrap(), EventOutcome::Processed);
    flow.driver.drive_once().await.unwrap();
    let events = flow.api.event_count().await;
    assert_eq!(send().await.unwrap(), EventOutcome::Duplicate);
    flow.driver.drive_once().await.unwrap();
    assert_eq!(flow.api.event_count().await, events);
    assert_eq!(
        flow.api
            .db
            .count("SELECT count(*) FROM import_jobs WHERE state = 'done'")
            .await,
        1
    );
}

#[tokio::test]
async fn f01_r26_event_of_an_unknown_or_foreign_job_is_ignored() {
    let flow = Flow::new(Script {
        hang: true,
        ..Script::default()
    })
    .await;
    flow.driver.drive_once().await.unwrap();
    let (id, job) = flow.ai.created().remove(0);
    let resource = json!({"type": "import", "id": job.resource_id});
    let states = || async {
        sqlx::query_scalar::<_, String>("SELECT state FROM import_jobs")
            .fetch_all(&flow.api.db.pool)
            .await
            .unwrap()
    };
    let unknown = json!({"job_id": Uuid::now_v7(), "kind": job.kind, "requested_by": "content",
        "resource": resource, "result_version": 1});
    flow.deliver(COMPLETED, unknown).await;
    let foreign = json!({"job_id": id, "kind": job.kind, "requested_by": "practice",
        "resource": resource, "result_version": 1});
    flow.deliver(COMPLETED, foreign).await;
    let other_kind = json!({"job_id": id, "kind": "import.ocr", "requested_by": "content",
        "resource": resource, "result_version": 1});
    flow.deliver(COMPLETED, other_kind).await;
    assert_eq!(states().await, ["waiting"]);
    assert_eq!(
        flow.api
            .db
            .count("SELECT count(*) FROM import_job_events")
            .await,
        0
    );
    let real = json!({"job_id": id, "kind": job.kind, "requested_by": "content",
        "resource": resource, "result_version": 1});
    flow.deliver(COMPLETED, real).await;
    assert_eq!(states().await, ["done"]);
}

#[tokio::test]
async fn f01_r26_an_event_that_arrives_before_the_job_id_is_kept() {
    let flow = Flow::new(Script {
        hang: true,
        ..Script::default()
    })
    .await;
    flow.driver.drive_once().await.unwrap();
    let (id, job) = flow.ai.created().remove(0);
    sqlx::query("UPDATE import_jobs SET state = 'new', job_id = NULL")
        .execute(&flow.api.db.pool)
        .await
        .unwrap();
    let payload = json!({"job_id": id, "kind": job.kind, "code": "FILE_CORRUPT", "retryable": false,
        "resource": {"type": "import", "id": job.resource_id}});
    flow.deliver(FAILED, payload).await;
    flow.driver.drive_once().await.unwrap();
    let (state, code): (String, Option<String>) =
        sqlx::query_as("SELECT state, code FROM import_jobs")
            .fetch_one(&flow.api.db.pool)
            .await
            .unwrap();
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("failed", Some("FILE_CORRUPT"))
    );
    flow.driver.drive_once().await.unwrap();
    let step = flow.step("paged").await;
    assert_eq!(step["status"], "failed");
    assert_eq!(step["code"], "FILE_CORRUPT");
    assert_eq!(step["retryable"], false);
}

fn all_other(_: i64) -> &'static str {
    "other"
}

fn eleven_questions(page: i64) -> &'static str {
    if page <= 11 {
        "listening_questions"
    } else {
        "other"
    }
}

#[tokio::test]
async fn f01_r25_only_the_question_and_answer_pages_go_to_ocr() {
    let flow = finished(Script::default()).await;
    let ocr = &flow.jobs_of("import.ocr").await[0];
    let key = |page: i64| {
        let suffix = if page == QR_PAGE { "c.png" } else { ".jpg" };
        let tail = if page == QR_PAGE {
            format!("p{page:03}{suffix}")
        } else {
            format!("p{page:03}.jpg")
        };
        let owner = flow.owner.user_id;
        format!("imports/{owner}/{}/{}/{tail}", flow.import, flow.pdf)
    };
    let pages = |list: &Value| -> Vec<(i64, String)> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|p| {
                (
                    p["pdf_page"].as_i64().unwrap(),
                    p["image_key"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let expected: Vec<(i64, String)> = (3..=6).map(|p| (p, key(p))).collect();
    assert_eq!(pages(&ocr.input["question_pages"]), expected);
    assert_eq!(pages(&ocr.input["answer_pages"]), vec![(7, key(7))]);
    assert_eq!(ocr.input["skill"], "listening");
    let text = ocr.input.to_string();
    assert!(!text.contains(".pdf") && !text.contains("My Practice"));
    let transcript = &flow.jobs_of("import.transcript").await[0];
    let listed: Vec<i64> = transcript.input["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["pdf_page"].as_i64().unwrap())
        .collect();
    assert_eq!(listed, [8, 9]);
    let roles = flow.jobs_of("import.page_roles").await;
    assert_eq!(roles.len(), 1, "12 pages go in one job");
    assert_eq!(roles[0].input["pages"].as_array().unwrap().len(), 12);
}

#[tokio::test]
async fn f01_r25_no_question_pages_and_too_many_pages_fail_without_a_model_call() {
    let none = Flow::new(Script {
        roles: Some(all_other),
        ..Script::default()
    })
    .await;
    none.pump().await;
    let step = none.step("recognized").await;
    assert_eq!(
        (step["status"].as_str(), step["code"].as_str()),
        (Some("failed"), Some("NO_QUESTION_PAGES"))
    );
    assert_eq!(step["retryable"], false);
    assert!(none.jobs_of("import.ocr").await.is_empty());
    let many = Flow::new(Script {
        roles: Some(eleven_questions),
        ..Script::default()
    })
    .await;
    many.pump().await;
    let step = many.step("recognized").await;
    assert_eq!(step["code"], "TOO_MANY_PAGES");
    assert!(many.jobs_of("import.ocr").await.is_empty());
}

#[tokio::test]
async fn f01_r03_ocr_output_becomes_a_listening_draft() {
    let flow = finished(Script::default()).await;
    let db = &flow.api.db;
    assert_eq!(db.count("SELECT count(*) FROM questions").await, 40);
    for part in 1..=4 {
        let in_part: i64 = sqlx::query_scalar("SELECT count(*) FROM questions WHERE part = $1")
            .bind(part)
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert!(in_part >= 1, "part {part}");
    }
    assert_eq!(
        db.count("SELECT count(*) FROM answers WHERE source = 'original'")
            .await,
        40
    );
    assert_eq!(db.count("SELECT count(*) FROM answer_groups").await, 1);
    let kind: String =
        sqlx::query_scalar("SELECT kind FROM question_groups WHERE first_question = 40")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(kind, "unknown");
    let limit: (Option<i32>, Option<i32>) = sqlx::query_as(
        "SELECT word_limit_words, word_limit_numbers FROM questions WHERE number = 1",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(limit, (Some(2), Some(1)));
    let (title, source): (String, String) = sqlx::query_as(
        "SELECT t.title, t.source_kind FROM tests t JOIN test_sets s ON s.id = t.test_set_id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        (title.as_str(), source.as_str()),
        ("My Practice Test", "user_upload")
    );
    let (number, visibility): (i32, String) =
        sqlx::query_as("SELECT number, visibility FROM tests")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!((number, visibility.as_str()), (1, "private"));
}

#[tokio::test]
async fn f01_r18_variants_wait_for_approval() {
    let flow = finished(Script::default()).await;
    let flags: Vec<String> =
        sqlx::query_scalar("SELECT unnest(flags) FROM questions WHERE number = 1")
            .fetch_all(&flow.api.db.pool)
            .await
            .unwrap();
    assert!(flags.contains(&"NEEDS_CHECK_OCR".to_owned()), "{flags:?}");
    let others: i64 = flow
        .api
        .db
        .count("SELECT count(*) FROM questions WHERE 'NEEDS_CHECK_OCR' = ANY(flags)")
        .await;
    assert_eq!(others, 2, "question 1 and the unknown group of question 40");
    assert_eq!(
        flow.state().await["sections"]["listening"]["needs_check"],
        2
    );
}

#[tokio::test]
async fn f01_r26_bad_shape_fails_the_step_with_needs_check_and_retry_runs_it_again() {
    let flow = Flow::new(Script {
        ocr_null: true,
        ..Script::default()
    })
    .await;
    flow.pump().await;
    let step = flow.step("recognized").await;
    assert_eq!(step["status"], "failed");
    assert_eq!(step["code"], "NEEDS_CHECK");
    assert_eq!(step["retryable"], true);
    assert_eq!(flow.state().await["state"], "failed");
    let keys_before = flow.ai.asked_keys();
    let reply = flow
        .api
        .post_json(
            flow.owner,
            &path(&flow.import, "/retry"),
            &json!({"step": "recognized"}),
        )
        .await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    flow.driver.drive_once().await.unwrap();
    let keys_after = flow.ai.asked_keys();
    let new: Vec<_> = keys_after
        .iter()
        .filter(|k| !keys_before.contains(k))
        .collect();
    assert_eq!(new.len(), 1, "the retry asks again with a new key");
    let attempt: i32 =
        sqlx::query_scalar("SELECT max(attempt) FROM import_jobs WHERE step = 'recognized'")
            .fetch_one(&flow.api.db.pool)
            .await
            .unwrap();
    assert_eq!(attempt, 2);
    assert_eq!(
        flow.jobs_of("import.page_roles").await.len(),
        1,
        "roles are not asked again"
    );
    assert_eq!(
        flow.jobs_of("import.page_split").await.len(),
        1,
        "the retry runs the failed step alone"
    );
}

#[tokio::test]
async fn f01_r09_one_bad_audio_part_keeps_the_other_three() {
    let flow = finished(Script {
        stt_fails: vec![3],
        ..Script::default()
    })
    .await;
    let state = flow.state().await;
    assert_eq!(state["state"], "preview", "{state}");
    for name in ["transcribed", "aligned"] {
        let step = flow.step(name).await;
        assert_eq!(step["status"], "done", "{name}");
        assert_eq!(step["warnings"], 1, "{name}");
        let parts = step["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 4, "{name}");
        let bad: Vec<&Value> = parts.iter().filter(|p| p["status"] == "failed").collect();
        assert_eq!(bad.len(), 1);
        assert_eq!(
            (bad[0]["part"].as_i64(), bad[0]["code"].as_str()),
            (Some(3), Some("STT_FAILED"))
        );
    }
    let db = &flow.api.db;
    let audio: Vec<i32> = sqlx::query_scalar("SELECT part FROM section_audio ORDER BY part")
        .fetch_all(&db.pool)
        .await
        .unwrap();
    assert_eq!(audio, [1, 2, 4]);
    let timed: Vec<i32> = sqlx::query_scalar(
        "SELECT DISTINCT t.part FROM transcripts t JOIN transcript_sentences s ON s.transcript_id = t.id \
         WHERE s.start_ms IS NOT NULL ORDER BY 1",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(timed, [1, 2, 4]);
    let texts: i64 = db
        .count("SELECT count(*) FROM transcripts WHERE part = 3")
        .await;
    assert_eq!(texts, 1, "the text of part 3 stays, untimed");
    assert_eq!(flow.jobs_of("import.align").await.len(), 3);
}

#[tokio::test]
async fn f01_r09_failed_transcript_job_fails_aligned() {
    let flow = Flow::new(Script {
        transcript_fails: true,
        ..Script::default()
    })
    .await;
    flow.confirm_audio().await;
    flow.pump().await;
    let step = flow.step("aligned").await;
    assert_eq!(step["status"], "failed");
    assert_eq!(step["code"], "PROVIDER_UNAVAILABLE");
    assert_eq!(step["retryable"], true);
    assert_eq!(flow.step("recognized").await["status"], "done");
    assert_eq!(
        flow.api.db.count("SELECT count(*) FROM questions").await,
        40
    );
    assert_eq!(
        flow.api.db.count("SELECT count(*) FROM transcripts").await,
        0
    );
}

#[tokio::test]
async fn f01_r17_evidence_and_times_are_merged_without_touching_user_edits() {
    let flow = finished(Script::default()).await;
    let db = &flow.api.db;
    let version: Uuid = sqlx::query_scalar("SELECT id FROM section_versions")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE questions SET prompt = 'My own prompt' WHERE number = 5")
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE questions SET flags = ARRAY['MY_FLAG'] WHERE number = 6")
        .execute(&db.pool)
        .await
        .unwrap();
    let question: Uuid = sqlx::query_scalar("SELECT id FROM questions WHERE number = 5")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO answers (id, question_id, source, accepted, created_at) \
         VALUES ($1, $2, 'user', '[\"mine\"]'::jsonb, now())",
    )
    .bind(Uuid::now_v7())
    .bind(question)
    .execute(&db.pool)
    .await
    .unwrap();
    let transcript = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO transcripts (id, section_version_id, part, source, revision, created_at) \
         VALUES ($1, $2, 1, 'user', 1, now())",
    )
    .bind(transcript)
    .bind(version)
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO transcript_sentences (transcript_id, seq, text, underlined, words) \
         VALUES ($1, 1, 'my words', false, '[]'::jsonb)",
    )
    .bind(transcript)
    .execute(&db.pool)
    .await
    .unwrap();
    let before = flow.step("aligned").await;
    let flags_of = |number: i32| async move {
        sqlx::query_scalar::<_, String>("SELECT unnest(flags) FROM questions WHERE number = $1")
            .bind(number)
            .fetch_all(&db.pool)
            .await
            .unwrap()
    };
    assert_eq!(flags_of(1).await.len(), 2);

    let swapped: Vec<Value> = flow
        .audio
        .iter()
        .zip([2, 1, 3, 4])
        .map(|(file, part)| json!({"file_id": file, "test": 1, "part": part}))
        .collect();
    let reply = flow
        .api
        .put_json(
            flow.owner,
            &path(&flow.import, "/audio-map"),
            &json!({"items": swapped}),
        )
        .await;
    assert_eq!(reply.status, 200);
    flow.pump().await;
    assert_eq!(flow.state().await["state"], "preview");
    assert_eq!(flow.step("aligned").await["status"], before["status"]);

    let prompt: String = sqlx::query_scalar("SELECT prompt FROM questions WHERE number = 5")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(prompt, "My own prompt");
    assert_eq!(flags_of(6).await, ["MY_FLAG"]);
    let mine: i64 = db
        .count("SELECT count(*) FROM answers WHERE source = 'user'")
        .await;
    assert_eq!(mine, 1);
    let user_text: String = sqlx::query_scalar(
        "SELECT s.text FROM transcripts t JOIN transcript_sentences s ON s.transcript_id = t.id \
         WHERE t.source = 'user'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(user_text, "my words");
    let file_of_part_1: Uuid =
        sqlx::query_scalar("SELECT file_id FROM section_audio WHERE part = 1")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(
        file_of_part_1, flow.audio[1],
        "the audio follows the new map"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM transcripts WHERE source = 'book'")
            .await,
        4
    );
    assert_eq!(db.count("SELECT count(*) FROM question_evidence").await, 2);
    assert!(
        flags_of(1)
            .await
            .contains(&"NEEDS_CHECK_EVIDENCE".to_owned())
    );
    assert_eq!(db.count("SELECT count(*) FROM questions").await, 40);
}

#[tokio::test]
async fn f01_r26_recognized_does_not_overwrite_an_edited_draft() {
    let flow = finished(Script::default()).await;
    let db = &flow.api.db;
    let version: Uuid = sqlx::query_scalar("SELECT id FROM section_versions")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO section_edit_log (id, section_version_id, seq, op_id, kind, target, before, after, created_at) \
         VALUES ($1, $2, 1, $3, 'set_answer', 5, '{}'::jsonb, '{}'::jsonb, now())",
    )
    .bind(Uuid::now_v7())
    .bind(version)
    .bind(Uuid::now_v7())
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE questions SET prompt = 'Edited' WHERE number = 5")
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE import_steps SET status = 'failed', code = 'PROVIDER_TIMEOUT', retryable = true WHERE name = 'recognized'")
        .execute(&db.pool)
        .await
        .unwrap();
    let reply = flow
        .api
        .post_json(
            flow.owner,
            &path(&flow.import, "/retry"),
            &json!({"step": "recognized"}),
        )
        .await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    flow.pump().await;
    let step = flow.step("recognized").await;
    assert_eq!(step["status"], "done");
    assert_eq!(step["code"], "DRAFT_KEPT");
    assert_eq!(step["warnings"], 1);
    let prompt: String = sqlx::query_scalar("SELECT prompt FROM questions WHERE number = 5")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(prompt, "Edited");
    assert_eq!(db.count("SELECT count(*) FROM section_edit_log").await, 1);
    assert_eq!(flow.state().await["state"], "preview");
}

#[tokio::test]
async fn f01_r03_user_b_cannot_see_or_drive_user_a_import() {
    let flow = Flow::new(Script {
        hang: true,
        ..Script::default()
    })
    .await;
    flow.driver.drive_once().await.unwrap();
    let stranger = Caller::new();
    let reply = flow.api.get_import(stranger, &flow.import).await;
    assert_eq!(reply.status, 404);
    let retry = flow
        .api
        .post_json(
            stranger,
            &path(&flow.import, "/retry"),
            &json!({"step": "paged"}),
        )
        .await;
    assert_eq!(retry.status, 404);
    for (_, job) in flow.ai.created() {
        assert_eq!(job.user_id, flow.owner.user_id);
    }
    let other_file = flow
        .api
        .db
        .insert_file(stranger.user_id, "pdf", "pdf", "b.pdf", &sha(77))
        .await;
    let other = flow
        .api
        .create_import(stranger, "test", &[other_file])
        .await
        .json();
    flow.driver.drive_once().await.unwrap();
    let (id, job) = flow.ai.created().remove(0);
    let payload = json!({"job_id": id, "kind": job.kind, "requested_by": "content",
        "resource": {"type": "import", "id": job.resource_id}, "result_version": 1});
    flow.deliver(COMPLETED, payload).await;
    let other_id = Uuid::parse_str(other["id"].as_str().unwrap()).unwrap();
    let states: Vec<String> =
        sqlx::query_scalar("SELECT state FROM import_jobs WHERE import_id = $1")
            .bind(other_id)
            .fetch_all(&flow.api.db.pool)
            .await
            .unwrap();
    assert!(states.iter().all(|state| state == "waiting"), "{states:?}");
    let own: Vec<String> = sqlx::query_scalar("SELECT state FROM import_jobs WHERE import_id = $1")
        .bind(Uuid::parse_str(&flow.import).unwrap())
        .fetch_all(&flow.api.db.pool)
        .await
        .unwrap();
    assert_eq!(own, ["done"]);
}

#[tokio::test]
async fn f01_r13_book_import_lists_tests_then_stops_at_recognized() {
    let flow = Flow::with_kind(Script::default(), "book").await;
    flow.pump().await;
    assert_eq!(flow.step("tests_detected").await["status"], "done");
    let detected = flow
        .api
        .send(
            flow.api
                .as_user(get(&path(&flow.import, "/detected-tests")), flow.owner),
        )
        .await;
    assert_eq!(detected.status, 200, "{}", detected.text());
    let tests = detected.json();
    let list = tests["items"]
        .as_array()
        .or_else(|| tests["tests"].as_array())
        .unwrap();
    assert_eq!(list.len(), 2);
    let detect = &flow.jobs_of("import.detect_tests").await[0];
    assert_eq!(detect.input["pages"].as_array().unwrap().len(), 12);
    assert!(detect.input["page_map"].as_array().unwrap().len() >= 10);
    let chosen = flow
        .api
        .post_json(
            flow.owner,
            &path(&flow.import, "/select-tests"),
            &json!({"tests": [1]}),
        )
        .await;
    assert_eq!(chosen.status, 202, "{}", chosen.text());
    let calls = flow.ai.created().len();
    flow.pump().await;
    let step = flow.step("recognized").await;
    assert_eq!(step["status"], "failed");
    assert_eq!(step["code"], "BOOK_FLOW_PENDING");
    assert_eq!(step["retryable"], false);
    assert_eq!(
        flow.ai.created().len(),
        calls,
        "no model call after the choice"
    );
}

#[tokio::test]
async fn f01_r26_job_stuck_longer_than_the_wait_fails_with_timeout() {
    let flow = Flow::new(Script {
        hang: true,
        ..Script::default()
    })
    .await;
    flow.driver.drive_once().await.unwrap();
    assert_eq!(flow.step("paged").await["status"], "pending");
    flow.api.clock.advance(3601);
    flow.driver.drive_once().await.unwrap();
    let step = flow.step("paged").await;
    assert_eq!(step["status"], "failed");
    assert_eq!(step["code"], "TIMEOUT");
    assert_eq!(step["retryable"], true);
}

#[tokio::test]
async fn f01_r26_nothing_is_driven_when_the_driver_never_runs() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let pdf = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "a.pdf", &sha(3))
        .await;
    let reply = api.create_import(owner, "test", &[pdf]).await;
    let id = reply.json()["id"].as_str().unwrap().to_owned();
    let state = api.get_import(owner, &id).await.json();
    assert_eq!(state["state"], "uploaded");
    let steps = state["steps"].as_array().unwrap();
    assert!(steps.iter().all(|step| step["status"] != "failed"));
    assert_eq!(api.db.count("SELECT count(*) FROM import_jobs").await, 0);
    let _ = (post("/x"), bytes_with_head(b"x", 1));
}

#[tokio::test]
async fn f01_r26_an_infected_pdf_fails_the_step_and_marks_the_file() {
    let flow = Flow::new(Script::default()).await;
    flow.driver.drive_once().await.unwrap();
    let (id, job) = flow.ai.created().remove(0);
    let payload = json!({"job_id": id, "kind": job.kind, "code": "FILE_INFECTED", "retryable": false,
        "resource": {"type": "import", "id": job.resource_id}});
    flow.deliver(FAILED, payload).await;
    flow.driver.drive_once().await.unwrap();
    let step = flow.step("paged").await;
    assert_eq!(
        (step["status"].as_str(), step["code"].as_str()),
        (Some("failed"), Some("FILE_INFECTED"))
    );
    let scan: String = sqlx::query_scalar("SELECT scan_state FROM files WHERE id = $1")
        .bind(flow.pdf)
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();
    assert_eq!(scan, "infected");
}

#[tokio::test]
async fn f01_r26_checked_fails_when_no_file_is_usable() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let pdf = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "a.pdf", &sha(3))
        .await;
    let reply = api.create_import(owner, "test", &[pdf]).await;
    let id = reply.json()["id"].as_str().unwrap().to_owned();
    sqlx::query("UPDATE files SET scan_state = 'infected' WHERE id = $1")
        .bind(pdf)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let ai = Arc::new(ScriptedAiMedia::new(|_| Scripted::Hang));
    let driver = Driver::new(
        api.db.pool.clone(),
        api.clock.clone(),
        api.state.ids.clone(),
        ai,
        JOB_WAIT,
    );
    driver.drive_once().await.unwrap();
    let state = api.get_import(owner, &id).await.json();
    let step = state["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "checked")
        .unwrap();
    assert_eq!(
        (step["status"].as_str(), step["code"].as_str()),
        (Some("failed"), Some("FILE_REJECTED"))
    );
}

#[test]
fn contract_the_generated_client_and_the_contract_carry_parts_on_steps() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/api");
    let yaml = std::fs::read_to_string(root.join("openapi/content.yaml")).unwrap();
    assert!(yaml.contains("parts:") && yaml.contains("Only on `transcribed` and `aligned`"));
    let client = std::fs::read_to_string(root.join("src/generated/content.ts")).unwrap();
    assert!(client.contains("parts?: {"), "regenerate packages/api");
}

fn no_transcript_roles(page: i64) -> &'static str {
    match page {
        8 | 9 => "other",
        other => fixture_role(other),
    }
}

/// Words the way the speech engine stores them: two sentences, one doubtful word.
fn words_file() -> Vec<u8> {
    let word = |text: &str, start: i64, confidence: f64| json!({"text": text, "start_ms": start, "end_ms": start + 400, "confidence": confidence});
    serde_json::to_vec(&json!({
        "language": "en", "duration_ms": 600_000, "provider": "fake", "model": "fake",
        "words": [
            word("Welcome", 1_000, 0.95), word("to", 1_500, 0.9),
            word("the", 2_000, 0.9), word("library.", 2_500, 0.59),
            word("Please", 9_000, 0.9), word("sit.", 9_500, 0.9),
        ]
    }))
    .unwrap()
}

async fn put_words(flow: &Flow, parts: std::ops::RangeInclusive<i64>) {
    for part in parts {
        let key = format!(
            "imports/{}/{}/stt/part{part}.json",
            flow.owner.user_id, flow.import
        );
        flow.api
            .state
            .objects
            .put_object(&key, words_file())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn f01_r07_part_without_book_transcript_gets_a_stt_transcript() {
    let script = Script {
        roles: Some(no_transcript_roles),
        ..Script::default()
    };
    let flow = Flow::new(script).await;
    flow.confirm_audio().await;
    put_words(&flow, 1..=4).await;
    flow.pump().await;
    assert_eq!(flow.state().await["state"], "preview");
    let db = &flow.api.db;
    assert_eq!(
        db.count("SELECT count(*) FROM transcripts WHERE source = 'stt'")
            .await,
        4
    );
    assert_eq!(
        db.count("SELECT count(*) FROM transcripts WHERE source = 'book'")
            .await,
        0
    );
    assert_eq!(
        db.count("SELECT count(*) FROM transcript_sentences").await,
        8
    );
    assert_eq!(
        db.count(
            "SELECT count(*) FROM transcript_sentences, jsonb_array_elements(words) w \
             WHERE (w->>'confidence')::float < 0.6"
        )
        .await,
        4
    );
}

#[tokio::test]
async fn f01_r07_a_part_with_a_book_transcript_keeps_the_book_transcript() {
    let flow = Flow::new(Script::default()).await;
    flow.confirm_audio().await;
    put_words(&flow, 1..=4).await;
    flow.pump().await;
    let db = &flow.api.db;
    assert_eq!(
        db.count("SELECT count(*) FROM transcripts WHERE source = 'stt'")
            .await,
        0
    );
    assert_eq!(
        db.count("SELECT count(*) FROM transcripts WHERE source = 'book'")
            .await,
        4
    );
}

#[tokio::test]
async fn f01_r07_unreadable_words_fail_only_their_part() {
    let script = Script {
        roles: Some(no_transcript_roles),
        ..Script::default()
    };
    let flow = Flow::new(script).await;
    flow.confirm_audio().await;
    put_words(&flow, 1..=3).await;
    flow.pump().await;
    let aligned = flow.step("aligned").await;
    let parts = aligned["parts"].as_array().unwrap();
    assert_eq!(parts[3]["status"], "failed");
    assert_eq!(parts[3]["code"], "STT_FAILED");
    assert_eq!(
        flow.api
            .db
            .count("SELECT count(*) FROM transcripts WHERE source = 'stt'")
            .await,
        3
    );
}

const SUGGEST_KIND: &str = "import.answer_suggest";

async fn unanswered_flow() -> Flow {
    finished(Script {
        unanswered: vec![1, 2, 3, 4],
        ..Script::default()
    })
    .await
}

async fn suggest_job(flow: &Flow) -> Uuid {
    let jobs: Vec<Uuid> = flow
        .ai
        .created()
        .into_iter()
        .filter(|(_, job)| job.kind == SUGGEST_KIND)
        .map(|(id, _)| id)
        .collect();
    assert_eq!(jobs.len(), 1, "one suggestion job per draft revision");
    jobs[0]
}

async fn hash_of(flow: &Flow, number: i32) -> String {
    sqlx::query_scalar("SELECT encode(question_hash, 'hex') FROM questions WHERE number = $1")
        .bind(number)
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap()
}

/// The id of sentence `seq` of the book transcript of `part`, as the material names it.
async fn sentence_of(flow: &Flow, part: i32, seq: i32) -> String {
    let transcript: Uuid =
        sqlx::query_scalar("SELECT id FROM transcripts WHERE part = $1 AND source = 'book'")
            .bind(part)
            .fetch_one(&flow.api.db.pool)
            .await
            .unwrap();
    content::domain::transcript::sentence_id(transcript, seq).to_string()
}

async fn proposal(flow: &Flow, number: i32, answer: &str, part: i32, seq: i32) -> Value {
    json!({
        "number": number,
        "question_hash": hash_of(flow, number).await,
        "answer": answer,
        "sentence_ids": [sentence_of(flow, part, seq).await],
        "confidence": 0.9,
    })
}

fn suggest_output(items: Vec<Value>) -> Value {
    json!({"draft_revision": 1, "min_confidence": 0.75, "skipped": 0, "questions": items})
}

async fn end_job(flow: &Flow, job_id: Uuid, outcome: Scripted) {
    let done = matches!(outcome, Scripted::Done(_));
    flow.ai.set_outcome(job_id, outcome);
    let resource = json!({"type": "import", "id": flow.import});
    if done {
        let payload = json!({"job_id": job_id, "kind": SUGGEST_KIND, "requested_by": "content",
            "resource": resource, "result_version": 1});
        flow.deliver(COMPLETED, payload).await;
    } else {
        let payload = json!({"job_id": job_id, "kind": SUGGEST_KIND, "code": "PROVIDER_UNAVAILABLE",
            "retryable": true, "resource": resource});
        flow.deliver(FAILED, payload).await;
    }
    flow.driver.drive_once().await.unwrap();
}

fn done_with(output: Value) -> Scripted {
    result("answer_suggest@1", output)
}

fn import_id(flow: &Flow) -> Uuid {
    Uuid::parse_str(&flow.import).unwrap()
}

async fn current_ai(flow: &Flow, number: i32) -> Option<Value> {
    sqlx::query_scalar(
        "SELECT a.accepted FROM answers a JOIN questions q ON q.id = a.question_id \
         WHERE q.number = $1 AND a.source = 'ai' AND a.superseded_at IS NULL",
    )
    .bind(number)
    .fetch_optional(&flow.api.db.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn f01_r07_the_job_is_asked_once_for_a_draft_with_free_questions() {
    let flow = unanswered_flow().await;
    let job = flow
        .ai
        .created()
        .into_iter()
        .find(|(_, job)| job.kind == SUGGEST_KIND)
        .unwrap()
        .1;
    assert_eq!(
        job.input,
        json!({"import_id": flow.import, "skill": "listening"})
    );
    assert_eq!(job.priority(), "minutes");
    assert_eq!(flow.state().await["state"], "preview");
    suggest_job(&flow).await;
    flow.pump().await;
    suggest_job(&flow).await;

    let complete = finished(Script::default()).await;
    assert!(complete.jobs_of(SUGGEST_KIND).await.is_empty());
}

#[tokio::test]
async fn f01_r07_content_applies_only_to_unanswered_unchanged_questions() {
    let flow = unanswered_flow().await;
    let job = suggest_job(&flow).await;
    let items = vec![
        proposal(&flow, 1, "library", 1, 2).await,
        proposal(&flow, 2, "Monday", 1, 3).await,
        proposal(&flow, 3, "ignored", 1, 1).await,
        proposal(&flow, 4, "stale", 1, 1).await,
    ];
    let import = import_id(&flow);
    let preview = flow.api.section_get(flow.owner, import, "listening").await;
    let etag = preview.header("etag").unwrap();
    let edited = flow
        .api
        .section_patch(
            flow.owner,
            import,
            "listening",
            Some(&etag),
            &json!([{"op": "set_answer", "op_id": Uuid::now_v7(), "question": 3, "accepted": ["mine"]}]),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.text());
    sqlx::query(
        "UPDATE questions SET question_hash = decode(repeat('ab', 32), 'hex') WHERE number = 4",
    )
    .execute(&flow.api.db.pool)
    .await
    .unwrap();
    let before: String = sqlx::query_scalar("SELECT text FROM question_evidence e JOIN questions q ON q.id = e.question_id WHERE q.number = 1")
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();

    end_job(&flow, job, done_with(suggest_output(items))).await;

    assert_eq!(current_ai(&flow, 1).await, Some(json!(["library"])));
    assert_eq!(current_ai(&flow, 2).await, Some(json!(["Monday"])));
    assert_eq!(current_ai(&flow, 3).await, None);
    assert_eq!(current_ai(&flow, 4).await, None);
    let evidence = |number: i32| {
        let pool = flow.api.db.pool.clone();
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT e.text FROM question_evidence e JOIN questions q ON q.id = e.question_id WHERE q.number = $1",
            )
            .bind(number)
            .fetch_optional(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(evidence(1).await, Some(before));
    assert_eq!(evidence(2).await.as_deref(), Some("Part 1 sentence 3"));
    assert_eq!(evidence(3).await, None);
    let user: Value = sqlx::query_scalar(
        "SELECT a.accepted FROM answers a JOIN questions q ON q.id = a.question_id \
         WHERE q.number = 3 AND a.source = 'user' AND a.superseded_at IS NULL",
    )
    .fetch_one(&flow.api.db.pool)
    .await
    .unwrap();
    assert_eq!(user, json!(["mine"]));
    let after = flow.api.section_get(flow.owner, import, "listening").await;
    assert_ne!(after.header("etag").unwrap(), etag);
}

#[tokio::test]
async fn f01_r07_ai_answer_is_labelled_and_never_replaces_the_learner() {
    let flow = unanswered_flow().await;
    let job = suggest_job(&flow).await;
    let first = proposal(&flow, 1, "library", 1, 2).await;
    end_job(&flow, job, done_with(suggest_output(vec![first.clone()]))).await;
    let import = import_id(&flow);

    let preview = flow.api.section_get(flow.owner, import, "listening").await;
    let question = support::question_of(&preview.json(), 1);
    assert_eq!(question["answers"]["effective"]["source"], "ai");
    assert_eq!(
        question["answers"]["effective"]["accepted"],
        json!(["library"])
    );
    assert_eq!(question["answers"]["ai"]["accepted"], json!(["library"]));
    let warned: Vec<Value> = preview.json()["warnings"].as_array().unwrap().clone();
    assert!(
        !warned
            .iter()
            .any(|w| w["code"] == "NO_ANSWER" && w["question"] == 1)
    );

    let etag = preview.header("etag").unwrap();
    let edited = flow
        .api
        .section_patch(
            flow.owner,
            import,
            "listening",
            Some(&etag),
            &json!([{"op": "set_answer", "op_id": Uuid::now_v7(), "question": 1, "accepted": ["the library"]}]),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.text());
    let question = support::question_of(&edited.json(), 1);
    assert_eq!(question["answers"]["effective"]["source"], "user");
    assert_eq!(question["answers"]["ai"]["accepted"], json!(["library"]));

    let version: Uuid = sqlx::query_scalar("SELECT id FROM section_versions")
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();
    let later = content::domain::answer_suggest::parse_output(&suggest_output(vec![
        proposal(&flow, 1, "something else", 1, 2).await,
    ]));
    let mut tx = flow.api.db.pool.begin().await.unwrap();
    let applied = content::store::suggest::apply(&mut tx, flow.api.db.ctx(), version, &later)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(applied.answers, 0);
    assert_eq!(applied.dropped, 1);
    let again = flow.api.section_get(flow.owner, import, "listening").await;
    let question = support::question_of(&again.json(), 1);
    assert_eq!(
        question["answers"]["effective"]["accepted"],
        json!(["the library"])
    );
}

#[tokio::test]
async fn f01_r07_a_second_proposal_supersedes_the_first_ai_answer() {
    let flow = unanswered_flow().await;
    let job = suggest_job(&flow).await;
    end_job(
        &flow,
        job,
        done_with(suggest_output(vec![
            proposal(&flow, 2, "first", 1, 3).await,
        ])),
    )
    .await;
    let version: Uuid = sqlx::query_scalar("SELECT id FROM section_versions")
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();
    let again = content::domain::answer_suggest::parse_output(&suggest_output(vec![
        proposal(&flow, 2, "second", 1, 3).await,
    ]));
    let mut tx = flow.api.db.pool.begin().await.unwrap();
    content::store::suggest::apply(&mut tx, flow.api.db.ctx(), version, &again)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(current_ai(&flow, 2).await, Some(json!(["second"])));
    let rows: i64 = flow
        .api
        .db
        .count("SELECT count(*) FROM answers a JOIN questions q ON q.id = a.question_id WHERE q.number = 2 AND a.source = 'ai'")
        .await;
    assert_eq!(rows, 2);
}

#[tokio::test]
async fn f01_r07_complete_early_is_allowed_and_cancels_the_job() {
    let flow = unanswered_flow().await;
    let job = suggest_job(&flow).await;
    let late = proposal(&flow, 1, "library", 1, 2).await;
    let reply = flow
        .api
        .complete_import(flow.owner, import_id(&flow), true, Uuid::now_v7())
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let (state, code): (String, Option<String>) =
        sqlx::query_as("SELECT state, code FROM import_jobs WHERE kind = $1")
            .bind(SUGGEST_KIND)
            .fetch_one(&flow.api.db.pool)
            .await
            .unwrap();
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("failed", Some("IMPORT_COMPLETED"))
    );

    end_job(&flow, job, done_with(suggest_output(vec![late]))).await;
    assert_eq!(current_ai(&flow, 1).await, None);
    assert_eq!(
        flow.api
            .db
            .count("SELECT count(*) FROM answers WHERE source = 'ai'")
            .await,
        0
    );
}

#[tokio::test]
async fn f01_r07_failed_job_is_a_soft_warning() {
    let flow = unanswered_flow().await;
    let job = suggest_job(&flow).await;
    end_job(
        &flow,
        job,
        Scripted::Failed {
            code: "PROVIDER_UNAVAILABLE".to_owned(),
            retryable: true,
        },
    )
    .await;
    let import = import_id(&flow);
    let preview = flow.api.section_get(flow.owner, import, "listening").await;
    let warning = preview.json()["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["code"] == "AI_ANSWERS_UNAVAILABLE")
        .cloned()
        .unwrap();
    assert!(warning.get("question").is_none());
    let blocked = flow
        .api
        .complete_import(flow.owner, import, false, Uuid::now_v7())
        .await;
    assert_eq!(blocked.status, 422, "{}", blocked.text());
    let reply = flow
        .api
        .complete_import(flow.owner, import, true, Uuid::now_v7())
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());

    let calm = finished(Script {
        unanswered: vec![1],
        ..Script::default()
    })
    .await;
    let job = suggest_job(&calm).await;
    end_job(
        &calm,
        job,
        done_with(suggest_output(vec![proposal(&calm, 1, "x", 1, 2).await])),
    )
    .await;
    let preview = calm
        .api
        .section_get(calm.owner, import_id(&calm), "listening")
        .await;
    assert!(
        !preview.json()["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["code"] == "AI_ANSWERS_UNAVAILABLE")
    );
}

#[tokio::test]
async fn f01_r07_a_wrong_shape_result_is_dropped_softly() {
    let flow = unanswered_flow().await;
    let job = suggest_job(&flow).await;
    end_job(&flow, job, result("something_else@1", json!({}))).await;
    assert_eq!(
        flow.api
            .db
            .count("SELECT count(*) FROM answers WHERE source = 'ai'")
            .await,
        0
    );
    let (state, code): (String, Option<String>) =
        sqlx::query_as("SELECT state, code FROM import_jobs WHERE kind = $1")
            .bind(SUGGEST_KIND)
            .fetch_one(&flow.api.db.pool)
            .await
            .unwrap();
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("failed", Some("NEEDS_CHECK"))
    );
}

#[tokio::test]
async fn f01_r02_word_file_is_refused_clearly() {
    let only = Flow::with_files(Script::default(), "test", ("word", "docx"), &[]).await;
    only.confirm_audio().await;
    only.pump().await;
    let step = only.step("checked").await;
    assert_eq!(step["status"], "failed", "{step}");
    assert_eq!(step["code"], "WORD_NOT_SUPPORTED_YET");
    assert_eq!(step["retryable"], false);
    assert!(only.jobs_of("import.page_split").await.is_empty());

    let mixed = Flow::with_files(
        Script::default(),
        "test",
        ("pdf", "pdf"),
        &[("word", "docx")],
    )
    .await;
    mixed.confirm_audio().await;
    mixed.pump().await;
    let state = mixed.state().await;
    assert_eq!(state["state"], "preview", "{state}");
    let step = mixed.step("checked").await;
    assert_eq!(step["status"], "done");
    let word: Uuid = sqlx::query_scalar("SELECT id FROM files WHERE format = 'docx'")
        .fetch_one(&mixed.api.db.pool)
        .await
        .unwrap();
    assert_eq!(
        step["skipped"],
        json!([{"file_id": word, "code": "WORD_NOT_SUPPORTED_YET"}])
    );
    assert_eq!(step["warnings"], 1);
    let splits = mixed.jobs_of("import.page_split").await;
    assert_eq!(splits.len(), 1);
    assert_eq!(splits[0].input["file_id"], json!(mixed.pdf));
}

#[tokio::test]
async fn f01_r02_photo_enters_the_pipeline_as_one_page_job_and_keeps_the_doubt() {
    let flow = Flow::with_files(
        Script {
            unsure_page: Some(3),
            ..Script::default()
        },
        "test",
        ("image", "png"),
        &[],
    )
    .await;
    flow.confirm_audio().await;
    flow.pump().await;
    assert_eq!(flow.state().await["state"], "preview");
    let splits = flow.jobs_of("import.page_split").await;
    assert_eq!(splits.len(), 1);
    assert_eq!(splits[0].input["file_id"], json!(flow.pdf));
    let doubtful: Vec<i32> = sqlx::query_scalar(
        "SELECT pdf_page FROM import_pages WHERE rotation_unsure ORDER BY pdf_page",
    )
    .fetch_all(&flow.api.db.pool)
    .await
    .unwrap();
    assert_eq!(doubtful, [3]);
    let preview = flow
        .api
        .section_get(flow.owner, import_id(&flow), "listening")
        .await;
    let warnings = preview.json()["warnings"].as_array().unwrap().clone();
    let hint = warnings
        .iter()
        .find(|w| w["code"] == "PAGE_ROTATION_UNSURE")
        .unwrap_or_else(|| panic!("{warnings:?}"));
    assert_eq!(hint["page"], 3);
    let done = flow
        .api
        .complete_import(flow.owner, import_id(&flow), true, Uuid::now_v7())
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
}

#[tokio::test]
async fn f01_r02_an_unreadable_photo_ends_the_step_with_its_code() {
    let flow = Flow::with_files(
        Script {
            split_fails: Some("IMAGE_UNREADABLE"),
            ..Script::default()
        },
        "test",
        ("image", "png"),
        &[],
    )
    .await;
    flow.confirm_audio().await;
    flow.pump().await;
    let step = flow.step("paged").await;
    assert_eq!(step["status"], "failed", "{step}");
    assert_eq!(step["code"], "IMAGE_UNREADABLE");
    assert_eq!(step["retryable"], false);
}
