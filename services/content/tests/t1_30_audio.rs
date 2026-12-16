#![cfg(test)]

use crate::support;

use content::domain::flow::Step;
use content::domain::tree::{Evidence, SectionContent};
use serde_json::{Value, json};
use support::{
    Api, Caller, SeedTest, TreeSpec, bytes_with_head, get, listening_content, op_id, sha,
};
use uuid::Uuid;

const MP3_HEAD: &[u8] = b"ID3\x04\x00\x00\x00\x00\x00\x00";
const LENGTH_MS: i32 = 612_000;
const EVIDENCE_START: i32 = 184_200;

fn path(id: &str, tail: &str) -> String {
    format!("/api/v1/imports/{id}{tail}")
}

// ---- the audio map ----

struct Book {
    id: String,
    files: Vec<Uuid>,
}

async fn book_with_audio(api: &Api, owner: Caller, seed: u8, names: &[&str]) -> Book {
    let pdf = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "book.pdf", &sha(seed))
        .await;
    let mut ids = vec![pdf];
    for (index, name) in names.iter().enumerate() {
        let offset = u8::try_from(index).unwrap() + 1;
        ids.push(
            api.db
                .insert_file(owner.user_id, "audio", "mp3", name, &sha(seed + offset))
                .await,
        );
    }
    let reply = api.create_import(owner, "book", &ids).await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    Book {
        id: reply.json()["id"].as_str().unwrap().to_owned(),
        files: ids[1..].to_vec(),
    }
}

async fn audio_map(api: &Api, caller: Caller, id: &str) -> support::Reply {
    api.send(api.as_user(get(&path(id, "/audio-map")), caller))
        .await
}

fn summary(reply: &support::Reply) -> Vec<(Option<i64>, Option<i64>, String)> {
    reply.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["test"].as_i64(),
                item["part"].as_i64(),
                item["origin"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn f01_r15_names_t1_audio1_to_4_are_suggested_as_parts_1_to_4() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_with_audio(
        &api,
        owner,
        10,
        &[
            "t1_audio1.mp3",
            "T1_Audio2.MP3",
            "t1-audio3.wav",
            "t1_audio4.mp3",
            "intro.mp3",
        ],
    )
    .await;
    let reply = audio_map(&api, owner, &book.id).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["confirmed"], false);
    let suggested = |part: i64| (Some(1), Some(part), "suggested".to_owned());
    assert_eq!(
        summary(&reply),
        vec![
            suggested(1),
            suggested(2),
            suggested(3),
            suggested(4),
            (None, None, "none".to_owned())
        ]
    );
    let first = &reply.json()["items"][0];
    assert_eq!(first["file_id"], book.files[0].to_string());
    assert_eq!(first["filename"], "t1_audio1.mp3");
    assert!(first.get("duration_ms").is_none());
}

#[tokio::test]
async fn f01_r15_bad_or_clashing_names_get_no_suggestion() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let none = || (None, None, "none".to_owned());
    let clash = book_with_audio(&api, owner, 20, &["t1_audio1.mp3", "t1_audio1.wav"]).await;
    assert_eq!(
        summary(&audio_map(&api, owner, &clash.id).await),
        vec![none(), none()]
    );

    let book = book_with_audio(&api, owner, 30, &["t1_audio1.mp3", "t2_audio1.mp3"]).await;
    api.finish(&book.id, Step::Checked).await;
    api.finish(&book.id, Step::Paged).await;
    api.finish(&book.id, Step::TestsDetected).await;
    let chosen = api
        .post_json(
            owner,
            &path(&book.id, "/select-tests"),
            &json!({"tests": [2]}),
        )
        .await;
    assert_eq!(chosen.status, 202, "{}", chosen.text());
    assert_eq!(
        summary(&audio_map(&api, owner, &book.id).await),
        vec![none(), (Some(2), Some(1), "suggested".to_owned())]
    );
}

#[tokio::test]
async fn f01_r15_a_suggestion_waits_for_confirmation_and_changes_nothing() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let names = [
        "t1_audio1.mp3",
        "t1_audio2.mp3",
        "t1_audio3.mp3",
        "t1_audio4.mp3",
    ];
    let book = book_with_audio(&api, owner, 40, &names).await;
    api.finish(&book.id, Step::Checked).await;
    api.finish(&book.id, Step::Paged).await;
    api.finish(&book.id, Step::TestsDetected).await;
    let chosen = api
        .post_json(
            owner,
            &path(&book.id, "/select-tests"),
            &json!({"tests": [1]}),
        )
        .await;
    assert_eq!(chosen.status, 202, "{}", chosen.text());
    api.finish(&book.id, Step::Recognized).await;
    assert_eq!(api.requested("transcribed").await.len(), 1);
    let events = api.event_count().await;

    let first = audio_map(&api, owner, &book.id).await;
    let second = audio_map(&api, owner, &book.id).await;
    assert_eq!(first.json(), second.json());
    assert_eq!(first.json()["confirmed"], false);
    let stored = api
        .db
        .count("SELECT count(*) FROM import_files WHERE audio_test IS NOT NULL")
        .await;
    assert_eq!(stored, 0);
    assert_eq!(api.event_count().await, events);
    assert_eq!(api.requested("transcribed").await.len(), 1);

    let items: Vec<Value> = first.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| json!({"file_id": item["file_id"], "test": item["test"], "part": item["part"]}))
        .collect();
    let put = api
        .put_json(
            owner,
            &path(&book.id, "/audio-map"),
            &json!({"items": items}),
        )
        .await;
    assert_eq!(put.status, 200, "{}", put.text());
    let confirmed = audio_map(&api, owner, &book.id).await;
    assert_eq!(confirmed.json()["confirmed"], true);
    assert!(
        summary(&confirmed)
            .iter()
            .all(|(_, _, origin)| origin == "confirmed")
    );
    assert_eq!(api.requested("transcribed").await.len(), 2);
}

#[tokio::test]
async fn f01_r15_a_confirmation_can_be_taken_back() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = book_with_audio(&api, owner, 50, &["t1_audio1.mp3", "t1_audio2.mp3"]).await;
    let items = json!({"items": [
        {"file_id": book.files[0], "test": 1, "part": 3},
    ]});
    assert_eq!(
        api.put_json(owner, &path(&book.id, "/audio-map"), &items)
            .await
            .status,
        200
    );
    let confirmed = audio_map(&api, owner, &book.id).await;
    assert_eq!(
        summary(&confirmed),
        vec![
            (Some(1), Some(3), "confirmed".to_owned()),
            (None, None, "none".to_owned())
        ]
    );
    let back = api
        .put_json(owner, &path(&book.id, "/audio-map"), &json!({"items": []}))
        .await;
    assert_eq!(back.status, 200, "{}", back.text());
    let after = audio_map(&api, owner, &book.id).await;
    assert_eq!(after.json()["confirmed"], false);
    assert_eq!(
        summary(&after),
        vec![
            (Some(1), Some(1), "suggested".to_owned()),
            (Some(1), Some(2), "suggested".to_owned())
        ]
    );
    let twice = json!({"items": [
        {"file_id": book.files[0], "test": 1, "part": 1},
        {"file_id": book.files[1], "test": 1, "part": 1},
    ]});
    let refused = api
        .put_json(owner, &path(&book.id, "/audio-map"), &twice)
        .await;
    assert_eq!(refused.status, 422);
    assert_eq!(refused.code(), "PART_DUPLICATED");
}

#[tokio::test]
async fn f01_r19_user_b_gets_404_for_audio_map_of_a() {
    let api = Api::with_memory().await;
    let a = Caller::new();
    let b = Caller::new();
    let book = book_with_audio(&api, a, 60, &["t1_audio1.mp3"]).await;
    assert_eq!(audio_map(&api, a, &book.id).await.status, 200);
    let other = audio_map(&api, b, &book.id).await;
    let random = audio_map(&api, b, &Uuid::now_v7().to_string()).await;
    assert_eq!(other.status, 404);
    assert_eq!(other.without_trace(), random.without_trace());
    assert_eq!(
        api.send(get(&path(&book.id, "/audio-map"))).await.status,
        401
    );
}

// ---- cuts, silences and undo ----

struct Fixture {
    api: Api,
    owner: Caller,
    import: Uuid,
    version: Uuid,
}

fn long_content(spec: &TreeSpec, files: &[(i32, Uuid)]) -> SectionContent {
    let mut content = listening_content(spec, files);
    for file in &mut content.audio {
        file.duration_ms = Some(LENGTH_MS);
    }
    for group in &mut content.groups {
        for question in &mut group.questions {
            if question.number == 12 {
                question.evidence = Some(Evidence {
                    text: "the library".to_owned(),
                    start_ms: Some(EVIDENCE_START),
                    end_ms: Some(188_900),
                    align_score: Some(0.93),
                    page_number: None,
                    bbox: None,
                    sentence_seqs: Vec::new(),
                });
            }
        }
    }
    content
}

async fn fixture_with(api: Api, spec: &TreeSpec) -> Fixture {
    let owner = Caller::new();
    let import = api.import_in_preview(owner).await;
    let mut files = Vec::new();
    for part in &spec.audio_parts {
        files.push((
            *part,
            api.db.insert_audio_file(owner.user_id, "part.wav").await,
        ));
    }
    let content = long_content(spec, &files);
    let mut seed = SeedTest::new("Draft", spec);
    seed.import_id = Some(import);
    let seeded = api
        .seed_content(owner.user_id, &seed, &content, files)
        .await;
    api.clock.advance(60);
    Fixture {
        api,
        owner,
        import,
        version: seeded.version_id,
    }
}

async fn fixture() -> Fixture {
    fixture_with(Api::with_memory().await, &TreeSpec::default()).await
}

fn cut(part: i32, start: i64, end: i64) -> Value {
    json!({"op": "set_audio_cut", "op_id": op_id(), "part": part, "start_ms": start, "end_ms": end})
}

fn silence(part: i32, at: i64, duration: i64) -> Value {
    json!({"op": "insert_silence", "op_id": op_id(), "part": part, "at_ms": at, "duration_ms": duration})
}

impl Fixture {
    async fn tag(&self) -> String {
        let reply = self
            .api
            .section_get(self.owner, self.import, "listening")
            .await;
        reply.header("etag").unwrap()
    }

    async fn patch(&self, ops: Vec<Value>) -> support::Reply {
        let tag = self.tag().await;
        self.api
            .section_patch(
                self.owner,
                self.import,
                "listening",
                Some(&tag),
                &json!(ops),
            )
            .await
    }

    async fn undo(&self) -> Value {
        let reply = self
            .api
            .section_undo(self.owner, self.import, "listening")
            .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        reply.json()
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .bind(self.version)
            .fetch_one(&self.api.db.pool)
            .await
            .unwrap()
    }

    async fn revision(&self) -> i32 {
        sqlx::query_scalar("SELECT revision FROM section_versions WHERE id = $1")
            .bind(self.version)
            .fetch_one(&self.api.db.pool)
            .await
            .unwrap()
    }
}

fn plan_of(preview: &Value, part: i64) -> Value {
    preview["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["part"] == part)
        .map(|item| item["playback"].clone())
        .unwrap_or(Value::Null)
}

fn evidence_start(preview: &Value) -> Value {
    support::question_of(preview, 12)["evidence"]["start_ms"].clone()
}

#[tokio::test]
async fn f01_r06_cut_and_silence_change_only_the_plan_and_undo_restores_it() {
    let fx = fixture().await;
    let cut_reply = fx.patch(vec![cut(1, 5_000, 600_000)]).await;
    assert_eq!(cut_reply.status, 200, "{}", cut_reply.text());
    let after_cut = cut_reply.json();
    assert_eq!(plan_of(&after_cut, 1)["play_duration_ms"], 595_000);
    assert_eq!(plan_of(&after_cut, 1)["source_duration_ms"], LENGTH_MS);
    assert_eq!(evidence_start(&after_cut), EVIDENCE_START);

    let silence_reply = fx.patch(vec![silence(1, 300_000, 3_000)]).await;
    assert_eq!(silence_reply.status, 200, "{}", silence_reply.text());
    let after_silence = silence_reply.json();
    assert_eq!(
        plan_of(&after_silence, 1),
        json!({
            "source_duration_ms": 612000,
            "play_duration_ms": 598000,
            "segments": [
                {"kind": "audio", "source_start_ms": 5000, "source_end_ms": 300000, "play_start_ms": 0, "duration_ms": 295000},
                {"kind": "silence", "play_start_ms": 295000, "duration_ms": 3000},
                {"kind": "audio", "source_start_ms": 300000, "source_end_ms": 600000, "play_start_ms": 298000, "duration_ms": 300000},
            ]
        })
    );
    assert_eq!(evidence_start(&after_silence), EVIDENCE_START);
    assert_eq!(plan_of(&after_silence, 2)["play_duration_ms"], LENGTH_MS);

    let first_undo = fx.undo().await;
    assert_eq!(plan_of(&first_undo, 1)["play_duration_ms"], 595_000);
    assert_eq!(evidence_start(&first_undo), EVIDENCE_START);
    let second_undo = fx.undo().await;
    assert_eq!(
        plan_of(&second_undo, 1),
        json!({
            "source_duration_ms": 612000,
            "play_duration_ms": 612000,
            "segments": [
                {"kind": "audio", "source_start_ms": 0, "source_end_ms": 612000, "play_start_ms": 0, "duration_ms": 612000},
            ]
        })
    );
    assert_eq!(evidence_start(&second_undo), EVIDENCE_START);
    assert_eq!(
        fx.count("SELECT count(*) FROM audio_edits WHERE section_version_id = $1")
            .await,
        2,
        "edits are kept and only marked undone"
    );
    assert_eq!(
        fx.count(
            "SELECT count(*) FROM audio_edits WHERE section_version_id = $1 AND undone_at IS NOT NULL"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn f01_r06_original_file_is_never_touched() {
    let api = Api::with_s3().await;
    let owner = Caller::new();
    let bytes = bytes_with_head(MP3_HEAD, 4096);
    let (done, _) = api
        .upload_all(
            owner,
            "t1_audio1.mp3",
            std::slice::from_ref(&bytes),
            &sha(70),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    let file_id = Uuid::parse_str(done.json()["file_id"].as_str().unwrap()).unwrap();
    let snapshot = |api: &Api| {
        let pool = api.db.pool.clone();
        async move {
            let row: (String, i64, String, Option<String>) = sqlx::query_as(
                "SELECT sha256, size_bytes, storage_key, scan_state FROM files WHERE id = $1",
            )
            .bind(file_id)
            .fetch_one(&pool)
            .await
            .unwrap();
            row
        }
    };
    let before = snapshot(&api).await;
    let key = before.2.clone();
    let object = api.state.objects.read_head(&key, 8192).await.unwrap();
    assert_eq!(object, bytes);

    let import = api.import_in_preview(owner).await;
    let spec = TreeSpec {
        audio_parts: vec![],
        ..TreeSpec::default()
    };
    let mut content = long_content(&spec, &[(1, file_id)]);
    content.audio[0].duration_ms = Some(LENGTH_MS);
    let mut seed = SeedTest::new("Draft", &spec);
    seed.import_id = Some(import);
    api.seed_content(owner.user_id, &seed, &content, vec![(1, file_id)])
        .await;
    api.clock.advance(60);

    let mut tag = api
        .section_get(owner, import, "listening")
        .await
        .header("etag")
        .unwrap();
    for op in [cut(1, 1_000, 500_000), silence(1, 2_000, 3_000)] {
        let reply = api
            .section_patch(owner, import, "listening", Some(&tag), &json!([op]))
            .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        tag = reply.header("etag").unwrap();
    }
    api.section_undo(owner, import, "listening").await;
    api.section_undo(owner, import, "listening").await;
    let finished = api
        .complete_import(owner, import, true, Uuid::now_v7())
        .await;
    assert_eq!(finished.status, 200, "{}", finished.text());

    assert_eq!(snapshot(&api).await, before);
    assert_eq!(
        api.state.objects.read_head(&key, 8192).await.unwrap(),
        bytes
    );
    let link = api
        .post_json(
            owner,
            "/api/v1/media/links",
            &json!({"items": [{"type": "audio", "id": file_id}]}),
        )
        .await;
    assert_eq!(link.status, 200, "{}", link.text());
}

#[tokio::test]
async fn f01_r06_marks_outside_the_audio_are_refused() {
    let spec = TreeSpec {
        audio_parts: vec![1, 2, 3],
        ..TreeSpec::default()
    };
    let fx = fixture_with(Api::with_memory().await, &spec).await;
    let revision = fx.revision().await;
    let cases = [
        (
            cut(1, 0, i64::from(LENGTH_MS) + 1),
            422,
            "MARK_OUT_OF_RANGE",
            "ops[0].end_ms",
        ),
        (cut(1, 5_000, 5_000), 422, "MARK_ORDER", "ops[0].end_ms"),
        (cut(1, 9_000, 5_000), 422, "MARK_ORDER", "ops[0].end_ms"),
        (
            silence(1, i64::from(LENGTH_MS) + 1, 1_000),
            422,
            "MARK_OUT_OF_RANGE",
            "ops[0].at_ms",
        ),
        (
            silence(1, 1_000, 0),
            422,
            "OUT_OF_RANGE",
            "ops[0].duration_ms",
        ),
        (
            silence(1, 1_000, 600_001),
            422,
            "OUT_OF_RANGE",
            "ops[0].duration_ms",
        ),
        (cut(4, 0, 1_000), 422, "NO_AUDIO", "ops[0].part"),
        (silence(4, 0, 1_000), 422, "NO_AUDIO", "ops[0].part"),
    ];
    for (op, status, code, field) in cases {
        let reply = fx.patch(vec![op.clone()]).await;
        assert_eq!(reply.status, status, "{op}: {}", reply.text());
        assert_eq!(reply.code(), code, "{op}");
        assert_eq!(reply.json()["errors"][0]["field"], field, "{op}");
        assert_eq!(reply.json()["errors"][0]["code"], code, "{op}");
    }
    let mixed = fx
        .patch(vec![
            silence(1, 1_000, 500),
            cut(1, 0, i64::from(LENGTH_MS) + 1),
        ])
        .await;
    assert_eq!(mixed.status, 422);
    assert_eq!(mixed.json()["errors"][0]["field"], "ops[1].end_ms");
    assert_eq!(
        fx.count("SELECT count(*) FROM audio_edits WHERE section_version_id = $1")
            .await,
        0
    );
    assert_eq!(
        fx.count("SELECT count(*) FROM section_edit_log WHERE section_version_id = $1")
            .await,
        0
    );
    assert_eq!(fx.revision().await, revision);

    for _ in 0..2 {
        let batch: Vec<Value> = (0..100).map(|n| silence(2, n * 10, 1_000)).collect();
        let reply = fx.patch(batch).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
    }
    let over = fx.patch(vec![silence(2, 5, 1_000)]).await;
    assert_eq!(over.status, 422, "{}", over.text());
    assert_eq!(over.code(), "TOO_MANY_EDITS");
    assert_eq!(over.json()["errors"][0]["field"], "ops[0].part");
    let other_part = fx.patch(vec![silence(3, 5, 1_000)]).await;
    assert_eq!(other_part.status, 200);
}

#[tokio::test]
async fn f01_r06_the_newest_cut_wins_and_a_silence_outside_it_is_not_played() {
    let fx = fixture().await;
    assert_eq!(fx.patch(vec![cut(1, 1_000, 600_000)]).await.status, 200);
    assert_eq!(fx.patch(vec![silence(1, 2_000, 500)]).await.status, 200);
    let second = fx.patch(vec![cut(1, 5_000, 600_000)]).await;
    assert_eq!(second.status, 200, "{}", second.text());
    let plan = plan_of(&second.json(), 1);
    assert_eq!(plan["play_duration_ms"], 595_000);
    assert_eq!(
        plan["segments"],
        json!([{"kind": "audio", "source_start_ms": 5000, "source_end_ms": 600000, "play_start_ms": 0, "duration_ms": 595000}])
    );
    assert_eq!(
        fx.count(
            "SELECT count(*) FROM audio_edits WHERE section_version_id = $1 AND kind = 'silence' AND undone_at IS NULL"
        )
        .await,
        1,
        "the silence is stored"
    );
    let back = fx.undo().await;
    assert_eq!(
        plan_of(&back, 1)["segments"],
        json!([
            {"kind": "audio", "source_start_ms": 1000, "source_end_ms": 2000, "play_start_ms": 0, "duration_ms": 1000},
            {"kind": "silence", "play_start_ms": 1000, "duration_ms": 500},
            {"kind": "audio", "source_start_ms": 2000, "source_end_ms": 600000, "play_start_ms": 1500, "duration_ms": 598000},
        ])
    );
}

#[tokio::test]
async fn f01_r06_two_patches_at_once_do_not_double_apply() {
    let fx = fixture().await;
    let tag = fx.tag().await;
    let first_ops = json!([cut(1, 1_000, 2_000)]);
    let second_ops = json!([cut(1, 3_000, 4_000)]);
    let one = fx
        .api
        .section_patch(fx.owner, fx.import, "listening", Some(&tag), &first_ops);
    let two = fx
        .api
        .section_patch(fx.owner, fx.import, "listening", Some(&tag), &second_ops);
    let (a, b) = tokio::join!(one, two);
    let mut statuses = [a.status, b.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 412]);
    assert_eq!(
        fx.count("SELECT count(*) FROM audio_edits WHERE section_version_id = $1")
            .await,
        1
    );
    assert_eq!(
        fx.count("SELECT count(*) FROM section_edit_log WHERE section_version_id = $1")
            .await,
        1
    );
}
