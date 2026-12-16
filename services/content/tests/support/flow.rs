//! A scripted import run for the tests of the YouTube link, bad files and whole-exam files: the
//! driver of the import with a fake ai-media whose answers each test can bend.
#![allow(dead_code)]
#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::events::{Delivery, EventContext, Outcome as EventOutcome, handle_delivery};
use content::ai_media::fake::{Scripted, ScriptedAiMedia};
use content::ai_media::{JobResult, NewJob};
use content::driver::Driver;
use content::driver::events::{COMPLETED, CONSUMER, FAILED, JobEvents};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Api, Caller, Reply, post, sha};

pub const PAGES: i64 = 12;
pub const QR_PAGE: i64 = 4;
pub const JOB_WAIT: Duration = Duration::from_secs(3600);

pub fn path(id: &str, tail: &str) -> String {
    format!("/api/v1/imports/{id}{tail}")
}

/// What the scripted ai-media does besides the perfect run. A test changes it while the import
/// runs: the next job reads the new rules.
#[derive(Clone, Default)]
pub struct Rules {
    /// The role of each page; the default is the fixture layout.
    pub roles: Option<fn(i64) -> &'static str>,
    /// The pages of the split result; the default is `PAGES`.
    pub pages: Option<i64>,
    /// `import.page_split` of a file fails: `(code, retryable, page the event names)`.
    pub split_fails: BTreeMap<Uuid, (&'static str, bool, Option<i64>)>,
    /// `stt.words` of a file fails: `(code, retryable)`.
    pub stt_fails: BTreeMap<Uuid, (&'static str, bool)>,
    /// Questions the recognised section holds (40 when `None`).
    pub questions: Option<usize>,
}

pub fn fixture_role(page: i64) -> &'static str {
    match page {
        1 => "cover",
        2 => "insert",
        3..=6 => "listening_questions",
        7 => "listening_answers",
        8 | 9 => "listening_transcript",
        _ => "other",
    }
}

/// A whole-exam file: Listening pages as in the fixture, then Reading, Writing and Speaking.
pub fn whole_exam_role(page: i64) -> &'static str {
    match page {
        10..=14 => "reading",
        15 | 16 => "writing",
        17 | 18 => "speaking",
        other => fixture_role(other),
    }
}

pub fn page_split(unsure: Option<i64>, pages_total: i64) -> Value {
    let pages: Vec<Value> = (1..=pages_total)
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
    json!({"pages_total": pages_total, "scan": {"state": "clean", "engine": "builtin"}, "pages": pages})
}

/// 40 questions in four parts. Question 1 has a printed answer with a bracket.
pub fn ocr_output(questions: usize) -> Value {
    let mut output = full_ocr_output();
    if questions < 40 {
        keep_questions(&mut output, questions);
    }
    output
}

fn full_ocr_output() -> Value {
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

pub fn transcript_output(certain: bool) -> Value {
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

fn keep_questions(output: &mut Value, keep: usize) {
    let limit = i64::try_from(keep).unwrap_or(40);
    let Some(groups) = output["groups"].as_array_mut() else {
        return;
    };
    for group in groups.iter_mut() {
        if let Some(questions) = group["questions"].as_array_mut() {
            questions.retain(|question| question["number"].as_i64().unwrap_or(0) <= limit);
            let last = questions
                .iter()
                .filter_map(|question| question["number"].as_i64())
                .max();
            if let Some(last) = last {
                group["last_question"] = json!(last);
            }
        }
    }
    groups.retain(|group| {
        group["questions"]
            .as_array()
            .is_some_and(|questions| !questions.is_empty())
    });
}

pub fn result(schema: &str, output: Value) -> Scripted {
    Scripted::Done(JobResult {
        schema: schema.to_owned(),
        output: Some(output),
        warnings: Vec::new(),
    })
}

pub fn respond(rules: &Mutex<Rules>, job: &NewJob) -> Scripted {
    let rules = rules.lock().map(|rules| rules.clone()).unwrap_or_default();
    let file = job.input["file_id"]
        .as_str()
        .and_then(|text| Uuid::parse_str(text).ok());
    match job.kind.as_str() {
        "import.page_split" => {
            if let Some((code, retryable, _)) = file.and_then(|id| rules.split_fails.get(&id)) {
                return Scripted::Failed {
                    code: (*code).to_owned(),
                    retryable: *retryable,
                };
            }
            result(
                "page_split@1",
                page_split(None, rules.pages.unwrap_or(PAGES)),
            )
        }
        "import.page_roles" => {
            let role = rules.roles.unwrap_or(fixture_role);
            let pages: Vec<Value> = job.input["pages"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .map(|page| {
                    let n = page["pdf_page"].as_i64().unwrap_or(0);
                    json!({"pdf_page": n, "role": role(n)})
                })
                .collect();
            result("page_roles@1", json!({"pages": pages}))
        }
        "import.ocr" => result(
            "listening_section@1",
            ocr_output(rules.questions.unwrap_or(40)),
        ),
        "import.answer_suggest" | "import.classify" => Scripted::Hang,
        "stt.words" => {
            let part = job.input["part"].as_i64().unwrap_or(0);
            if let Some((code, retryable)) = file.and_then(|id| rules.stt_fails.get(&id)) {
                return Scripted::Failed {
                    code: (*code).to_owned(),
                    retryable: *retryable,
                };
            }
            result(
                "stt_words@1",
                json!({"part": part, "language": "en", "duration_ms": 600_000, "word_count": 3,
                    "words_key": job.input["source_key"]}),
            )
        }
        "import.transcript" => result("transcript@1", transcript_output(true)),
        "import.align" => {
            let part = job.input["part"].as_i64().unwrap_or(0);
            let sentences: Vec<Value> = job.input["sentences"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .map(|s| {
                    let seq = s["seq"].as_i64().unwrap_or(0);
                    json!({"seq": seq, "start_ms": seq * 1000, "end_ms": seq * 1000 + 900,
                        "match_ratio": 0.9, "low_match": false})
                })
                .collect();
            result(
                "alignment@1",
                json!({"part": part, "duration_ms": 600_000, "sentences": sentences}),
            )
        }
        other => panic!("unexpected kind {other}"),
    }
}

/// How the import of a test is made.
#[derive(Clone, Default)]
pub struct Spec {
    /// A YouTube link and the part it is for.
    pub youtube: Option<(&'static str, i64)>,
    /// More PDFs after the first one.
    pub extra_pdfs: usize,
    /// Four audio files (default) or none.
    pub no_audio: bool,
    pub rules: Rules,
}

pub struct Flow {
    pub api: Api,
    pub owner: Caller,
    pub ai: Arc<ScriptedAiMedia>,
    pub driver: Driver,
    pub rules: Arc<Mutex<Rules>>,
    pub import: String,
    /// The PDFs, first one first.
    pub pdfs: Vec<Uuid>,
    pub audio: Vec<Uuid>,
    delivered: Mutex<BTreeSet<Uuid>>,
}

impl Flow {
    pub async fn start(spec: Spec) -> Self {
        let api = Api::with_memory().await;
        let owner = Caller::new();
        let rules = Arc::new(Mutex::new(spec.rules.clone()));
        let for_script = rules.clone();
        let ai = Arc::new(ScriptedAiMedia::new(move |job| respond(&for_script, job)));
        let driver = Driver::new(
            api.db.pool.clone(),
            api.clock.clone(),
            api.state.ids.clone(),
            ai.clone(),
            JOB_WAIT,
        )
        .with_objects(api.state.objects.clone());
        let mut pdfs = Vec::new();
        for index in 0..=spec.extra_pdfs {
            let seed = if index == 0 {
                1
            } else {
                30 + u8::try_from(index).unwrap_or(0)
            };
            pdfs.push(
                api.db
                    .insert_file(
                        owner.user_id,
                        "pdf",
                        "pdf",
                        &format!("My Practice Test {index}.pdf"),
                        &sha(seed),
                    )
                    .await,
            );
        }
        let mut audio = Vec::new();
        if !spec.no_audio {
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
        }
        let files: Vec<Uuid> = pdfs.iter().chain(&audio).copied().collect();
        let mut body = json!({"kind": "test", "file_ids": files});
        if let (Some((url, part)), Some(map)) = (spec.youtube, body.as_object_mut()) {
            map.insert("youtube_url".to_owned(), json!(url));
            map.insert("youtube_part".to_owned(), json!(part));
        }
        let reply = api
            .send(api.as_user(post("/api/v1/imports").fresh_key().json(&body), owner))
            .await;
        assert_eq!(reply.status, 202, "{}", reply.text());
        let import = reply.json()["id"].as_str().unwrap_or_default().to_owned();
        Self {
            api,
            owner,
            ai,
            driver,
            rules,
            import,
            pdfs,
            audio,
            delivered: Mutex::new(BTreeSet::new()),
        }
    }

    pub fn set_rules(&self, change: impl FnOnce(&mut Rules)) {
        if let Ok(mut rules) = self.rules.lock() {
            change(&mut rules);
        }
    }

    pub async fn new_file(&self, kind: &str, extension: &str, seed: u8) -> Uuid {
        self.api
            .db
            .insert_file(
                self.owner.user_id,
                kind,
                extension,
                &format!("again.{extension}"),
                &sha(seed),
            )
            .await
    }

    pub async fn confirm_audio(&self) {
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

    pub async fn deliver_new(&self) -> bool {
        let mut moved = false;
        for (id, job) in self.ai.created() {
            let fresh = self
                .delivered
                .lock()
                .map(|mut set| set.insert(id))
                .unwrap_or(false);
            if !fresh {
                continue;
            }
            let resource = json!({"type": "import", "id": job.resource_id});
            match self.ai.outcome_of(id) {
                Some(Scripted::Done(_)) => {
                    let payload = json!({"job_id": id, "kind": job.kind, "requested_by": "content",
                        "resource": resource, "result_version": 1});
                    deliver(&self.api, COMPLETED, payload).await;
                    moved = true;
                }
                Some(Scripted::Failed { code, retryable }) => {
                    let mut payload = json!({"job_id": id, "kind": job.kind, "code": code,
                        "retryable": retryable, "resource": resource});
                    let page = job.input["file_id"]
                        .as_str()
                        .and_then(|text| Uuid::parse_str(text).ok())
                        .and_then(|file| {
                            self.rules
                                .lock()
                                .ok()?
                                .split_fails
                                .get(&file)
                                .and_then(|(_, _, page)| *page)
                        });
                    if let (Some(page), Some(map)) = (page, payload.as_object_mut()) {
                        map.insert("page".to_owned(), json!(page));
                    }
                    deliver(&self.api, FAILED, payload).await;
                    moved = true;
                }
                Some(Scripted::Hang) | None => {}
            }
        }
        moved
    }

    /// Drives and delivers until nothing moves.
    pub async fn pump(&self) {
        let mut idle = 0;
        for _ in 0..120 {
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

    pub async fn state(&self) -> Value {
        self.api.get_import(self.owner, &self.import).await.json()
    }

    pub async fn step(&self, name: &str) -> Value {
        self.state().await["steps"]
            .as_array()
            .and_then(|steps| steps.iter().find(|step| step["name"] == name).cloned())
            .unwrap_or_default()
    }

    pub fn jobs_of(&self, kind: &str) -> Vec<NewJob> {
        self.ai
            .created()
            .into_iter()
            .map(|(_, job)| job)
            .filter(|job| job.kind == kind)
            .collect()
    }

    /// `PUT /api/v1/imports/{id}/files/{slot}`.
    pub async fn replace(&self, slot: i64, file: Uuid) -> Reply {
        self.replace_as(self.owner, slot, file, Uuid::now_v7())
            .await
    }

    pub async fn replace_as(&self, caller: Caller, slot: i64, file: Uuid, key: Uuid) -> Reply {
        self.api
            .send(
                self.api.as_user(
                    super::put(&path(&self.import, &format!("/files/{slot}")))
                        .key(key)
                        .json(&json!({"file_id": file})),
                    caller,
                ),
            )
            .await
    }

    /// `PATCH /api/v1/imports/{id}/originals`.
    pub async fn move_pages(&self, caller: Caller, moves: &Value) -> Reply {
        self.api
            .send(
                self.api.as_user(
                    super::patch(&path(&self.import, "/originals"))
                        .fresh_key()
                        .json(&json!({"moves": moves})),
                    caller,
                ),
            )
            .await
    }

    pub async fn complete(&self, confirm: bool) -> Reply {
        self.api
            .send(
                self.api.as_user(
                    post(&path(&self.import, "/complete"))
                        .fresh_key()
                        .json(&json!({"visibility": "private", "confirm_warnings": confirm})),
                    self.owner,
                ),
            )
            .await
    }
}

pub async fn deliver(api: &Api, subject: &str, payload: Value) -> EventOutcome {
    let delivery = Delivery {
        subject: subject.to_owned(),
        headers: vec![
            ("Event-Id".to_owned(), Uuid::now_v7().to_string()),
            ("Occurred-At".to_owned(), "2027-01-15T08:00:00Z".to_owned()),
            ("Trace-Id".to_owned(), "trace".to_owned()),
            ("Schema-Version".to_owned(), "1".to_owned()),
        ],
        payload: serde_json::to_vec(&payload).unwrap_or_default(),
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
