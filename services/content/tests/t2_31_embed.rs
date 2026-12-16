//! A video that is only embedded (F01-R24, F01-R33): the import keeps the id and nothing else, the
//! owner pastes the transcript and marks the times, and a section with such a part is never an
//! exam.
#![cfg(test)]

use crate::support;

use content::domain::tree::{Embed, SectionContent};
use serde_json::{Value, json};
use support::flow::{Flow, Rules, Spec, path};
use support::{Api, Caller, Reply, SeedTest, TreeSpec, get, listening_content, patch, post, sha};
use uuid::Uuid;

const URL: &str = "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s";
const VIDEO: &str = "dQw4w9WgXcQ";

fn embed(part: i32) -> Embed {
    Embed {
        part,
        provider: "youtube".to_owned(),
        video_id: VIDEO.to_owned(),
    }
}

struct Fx {
    api: Api,
    owner: Caller,
    test_id: Uuid,
    section_id: Uuid,
    version_id: Uuid,
}

/// A finished Listening test of 40 questions with audio only for `audio_parts`, and a video for
/// each of `embed_parts`.
async fn finished(audio_parts: &[i32], embed_parts: &[i32]) -> Fx {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let spec = TreeSpec {
        audio_parts: audio_parts.to_vec(),
        ..TreeSpec::default()
    };
    let mut files = Vec::new();
    for part in audio_parts {
        files.push((
            *part,
            api.db.insert_audio_file(owner.user_id, "part.wav").await,
        ));
    }
    let mut content: SectionContent = listening_content(&spec, &files);
    content.embeds = embed_parts.iter().map(|part| embed(*part)).collect();
    let seeded = api
        .seed_content(
            owner.user_id,
            &SeedTest::new("Embedded", &spec),
            &content,
            files,
        )
        .await;
    let mut tx = api.db.pool.begin().await.unwrap();
    content::store::tree::lock_version(&mut tx, api.db.ctx(), owner.user_id, seeded.version_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE tests SET state = 'complete' WHERE id = $1")
        .bind(seeded.test_id)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let section_id = sqlx::query_scalar("SELECT id FROM sections WHERE test_id = $1")
        .bind(seeded.test_id)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    Fx {
        api,
        owner,
        test_id: seeded.test_id,
        section_id,
        version_id: seeded.version_id,
    }
}

async fn snapshot(fx: &Fx) -> Reply {
    fx.api
        .send(
            fx.api.as_service(
                post("/internal/v1/snapshots")
                    .fresh_key()
                    .json(&json!({"section_id": fx.section_id, "user_id": fx.owner.user_id})),
                "practice",
            ),
        )
        .await
}

async fn detail(fx: &Fx) -> Value {
    let reply = fx
        .api
        .send(
            fx.api
                .as_user(get(&format!("/api/v1/tests/{}", fx.test_id)), fx.owner),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

fn section_path(fx: &Fx) -> String {
    format!("/api/v1/sections/{}/transcript", fx.section_id)
}

async fn edit_as(fx: &Fx, caller: Caller, if_match: &str, key: Uuid, ops: &Value) -> Reply {
    fx.api
        .send(
            fx.api.as_user(
                patch(&section_path(fx))
                    .header("If-Match", if_match)
                    .key(key)
                    .json(&json!({"ops": ops})),
                caller,
            ),
        )
        .await
}

async fn edit(fx: &Fx, if_match: &str, ops: &Value) -> Reply {
    edit_as(fx, fx.owner, if_match, Uuid::now_v7(), ops).await
}

async fn read_edit(fx: &Fx) -> Reply {
    fx.api
        .send(fx.api.as_user(get(&section_path(fx)), fx.owner))
        .await
}

async fn learner(fx: &Fx, audio: bool) -> Reply {
    fx.api
        .send(fx.api.as_service(
            get(&format!(
                "/internal/v1/sections/{}/transcript?user_id={}&audio={audio}",
                fx.section_id, fx.owner.user_id
            )),
            "learning",
        ))
        .await
}

fn revision_of(reply: &Reply) -> String {
    reply.header("etag").unwrap_or_default()
}

fn part_of(body: &Value, part: i64) -> Value {
    body["parts"]
        .as_array()
        .and_then(|parts| parts.iter().find(|p| p["part"] == part).cloned())
        .unwrap_or_default()
}

fn paste(part: i64, text: &str) -> Value {
    json!([{"op": "paste_transcript", "part": part, "text": text}])
}

#[tokio::test]
async fn f01_r24_video_id_is_all_that_is_kept() {
    let flow = Flow::start(Spec {
        youtube: Some((URL, 2)),
        ..Spec::default()
    })
    .await;
    let row: (Option<String>, i32) =
        sqlx::query_as("SELECT youtube_video_id, youtube_part FROM imports WHERE id = $1")
            .bind(Uuid::parse_str(&flow.import).unwrap())
            .fetch_one(&flow.api.db.pool)
            .await
            .unwrap();
    assert_eq!(row, (Some(VIDEO.to_owned()), 2));
    flow.confirm_audio().await;
    flow.pump().await;
    for (_, job) in flow.ai.created() {
        let text = job.input.to_string();
        assert!(
            !text.contains(VIDEO) && !text.contains("youtube"),
            "no job knows the video: {}",
            job.kind
        );
    }
    let evil = flow
        .api
        .send(flow.api.as_user(
            post("/api/v1/imports").fresh_key().json(&json!({
                "kind": "test", "file_ids": flow.pdfs,
                "youtube_url": "https://evil.example/watch?v=dQw4w9WgXcQ"})),
            flow.owner,
        ))
        .await;
    assert_eq!(evil.status, 422, "{}", evil.text());
    assert_eq!(evil.json()["errors"][0]["field"], "youtube_url");
    assert_eq!(evil.json()["errors"][0]["code"], "INVALID");
}

#[test]
fn f01_r24_nothing_outside_the_parser_names_a_video_host() {
    fn walk(dir: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && !path.ends_with("domain/youtube.rs")
            {
                let text = std::fs::read_to_string(&path).unwrap();
                if text.contains("youtube.com") || text.contains("youtu.be") {
                    found.push(path.display().to_string());
                }
            }
        }
    }
    let mut found = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    assert!(found.is_empty(), "a video host is named in {found:?}");
}

#[tokio::test]
async fn f01_r24_youtube_part_is_validated() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let pdf = api
        .db
        .insert_file(owner.user_id, "pdf", "pdf", "a.pdf", &sha(1))
        .await;
    let create = |extra: Value| {
        let mut body = json!({"kind": "test", "file_ids": [pdf]});
        for (key, value) in extra.as_object().unwrap() {
            body[key] = value.clone();
        }
        api.send(api.as_user(post("/api/v1/imports").fresh_key().json(&body), owner))
    };
    for bad in [json!(0), json!(5), json!("two"), json!(1.5)] {
        let reply = create(json!({"youtube_url": URL, "youtube_part": bad})).await;
        assert_eq!(reply.status, 422, "{bad}: {}", reply.text());
        assert_eq!(reply.json()["errors"][0]["field"], "youtube_part");
    }
    let alone = create(json!({"youtube_part": 2})).await;
    assert_eq!(alone.status, 422, "{}", alone.text());
    assert_eq!(alone.json()["errors"][0]["field"], "youtube_part");

    let first = create(json!({"youtube_url": URL})).await;
    assert_eq!(first.status, 202, "{}", first.text());
    let part: i32 = sqlx::query_scalar("SELECT youtube_part FROM imports WHERE id = $1")
        .bind(Uuid::parse_str(first.json()["id"].as_str().unwrap()).unwrap())
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(part, 1, "absent means part 1");
    let same = create(json!({"youtube_url": URL, "youtube_part": 1})).await;
    assert_eq!(same.status, 409, "{}", same.text());
    assert_eq!(same.code(), "DUPLICATE_IMPORT");
    let other = create(json!({"youtube_url": URL, "youtube_part": 3})).await;
    assert_eq!(other.status, 202, "{}", other.text());
}

#[tokio::test]
async fn f01_r24_embed_reaches_the_draft_and_the_next_version() {
    let flow = Flow::start(Spec {
        youtube: Some((URL, 1)),
        ..Spec::default()
    })
    .await;
    let audio_of_parts_2_to_4: Vec<Value> = flow.audio[1..]
        .iter()
        .zip(2..)
        .map(|(file, part)| json!({"file_id": file, "test": 1, "part": part}))
        .collect();
    let map = flow
        .api
        .put_json(
            flow.owner,
            &path(&flow.import, "/audio-map"),
            &json!({"items": audio_of_parts_2_to_4}),
        )
        .await;
    assert_eq!(map.status, 200, "{}", map.text());
    flow.pump().await;
    assert_eq!(flow.state().await["state"], "preview");
    let rows: Vec<(i32, String, String)> =
        sqlx::query_as("SELECT part, provider, video_id FROM section_embeds")
            .fetch_all(&flow.api.db.pool)
            .await
            .unwrap();
    assert_eq!(rows, [(1, "youtube".to_owned(), VIDEO.to_owned())]);
    let preview = flow
        .api
        .send(
            flow.api
                .as_user(get(&path(&flow.import, "/sections/listening")), flow.owner),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.text());
    let first = part_of(&preview.json(), 1);
    assert_eq!(
        first["embed"],
        json!({"part": 1, "provider": "youtube", "video_id": VIDEO})
    );
    assert!(part_of(&preview.json(), 2).get("embed").is_none());

    let done = flow.complete(true).await;
    assert_eq!(done.status, 200, "{}", done.text());
    let test_id: Uuid = sqlx::query_scalar("SELECT id FROM tests")
        .fetch_one(&flow.api.db.pool)
        .await
        .unwrap();
    let tree = content::store::tree::load_latest_section(
        &flow.api.db.pool,
        flow.owner.user_id,
        test_id,
        content::domain::tree::Skill::Listening,
        content::store::tree::StateFilter::Complete,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(tree.content.embeds, [embed(1)]);
    let mut tx = flow.api.db.pool.begin().await.unwrap();
    let next = content::store::tree::save_section_draft(
        &mut tx,
        flow.api.db.ctx(),
        flow.owner.user_id,
        test_id,
        content::domain::tree::Skill::Listening,
        None,
        &tree.content,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(next.number, 2);
    let copied: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM section_embeds WHERE section_version_id = $1 AND video_id = $2",
    )
    .bind(next.version_id)
    .bind(VIDEO)
    .fetch_one(&flow.api.db.pool)
    .await
    .unwrap();
    assert_eq!(copied, 1, "the next version keeps the video");
    let _ = Rules::default();
}

#[tokio::test]
async fn f01_r33_embedded_part_is_never_an_exam() {
    let fx = finished(&[2, 3, 4], &[1]).await;
    let detail = detail(&fx).await;
    let section = &detail["sections"][0];
    assert_eq!(section["exam_allowed"], false);
    assert_eq!(section["complete"], true);
    assert_eq!(section["reasons"], json!(["EMBEDDED_AUDIO"]));
    let refused = snapshot(&fx).await;
    assert_eq!(refused.status, 422, "{}", refused.text());
    let codes: Vec<String> = refused.json()["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["code"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(codes, ["EMBEDDED_AUDIO"]);

    let with_audio = finished(&[1, 2, 3, 4], &[1]).await;
    assert_eq!(
        detail_of(&with_audio).await["sections"][0]["exam_allowed"],
        true
    );
    let allowed = snapshot(&with_audio).await;
    assert_eq!(
        allowed.status,
        200,
        "an audio file of the part wins: {}",
        allowed.text()
    );
}

async fn detail_of(fx: &Fx) -> Value {
    detail(fx).await
}

#[tokio::test]
async fn f01_r33_missing_audio_without_embed_is_unchanged() {
    let fx = finished(&[2, 3, 4], &[]).await;
    let detail = detail(&fx).await;
    assert_eq!(detail["sections"][0]["reasons"], json!(["MISSING_AUDIO"]));
    let both = finished(&[3, 4], &[1]).await;
    assert_eq!(
        detail_of(&both).await["sections"][0]["reasons"],
        json!(["MISSING_AUDIO", "EMBEDDED_AUDIO"]),
        "a part with a video is counted as such, the other one still misses audio"
    );
}

#[tokio::test]
async fn f01_r24_paste_makes_a_user_transcript() {
    let fx = finished(&[2, 3, 4], &[1]).await;
    let text = "Good morning. This is the city library.\nPlease hold the line!";
    let reply = edit(&fx, "W/\"0\"", &paste(1, text)).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    let first = part_of(&body, 1);
    assert_eq!(first["source"], "user");
    assert_eq!(
        first["embed"],
        json!({"provider": "youtube", "video_id": VIDEO})
    );
    let texts: Vec<&str> = first["sentences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        texts,
        [
            "Good morning.",
            "This is the city library.",
            "Please hold the line!"
        ]
    );
    assert!(
        first["sentences"][0].get("start_ms").is_none(),
        "no marks yet"
    );
    let stored: Vec<(String, Option<i32>, Option<String>)> = sqlx::query_as(
        "SELECT t.source, s.start_ms, s.origin FROM transcript_sentences s \
         JOIN transcripts t ON t.id = s.transcript_id WHERE t.section_version_id = $1 AND t.part = 1 \
         ORDER BY s.seq",
    )
    .bind(fx.version_id)
    .fetch_all(&fx.api.db.pool)
    .await
    .unwrap();
    assert!(
        stored
            .iter()
            .all(|(source, start, _)| source == "user" && start.is_none())
    );
    assert_ne!(revision_of(&reply), "W/\"0\"");

    let again = read_edit(&fx).await;
    assert_eq!(again.status, 200);
    assert_eq!(
        part_of(&again.json(), 1)["sentences"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    let mut tx = fx.api.db.pool.begin().await.unwrap();
    content::driver::merge::apply(
        &mut tx,
        fx.api.db.ctx(),
        fx.version_id,
        &content::driver::merge::Merge::default(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM transcripts WHERE section_version_id = $1 AND source = 'user' AND part = 1",
    )
    .bind(fx.version_id)
    .fetch_one(&fx.api.db.pool)
    .await
    .unwrap();
    assert_eq!(
        kept, 1,
        "a new run of the import never touches a user transcript"
    );
}

#[tokio::test]
async fn f01_r24_pasted_timestamps_become_marks() {
    let fx = finished(&[2, 3, 4], &[1]).await;
    let text = "0:05\nGood morning everyone\n0:12\nThis is the library\n1:03:07\nGoodbye";
    let reply = edit(&fx, "W/\"0\"", &paste(1, text)).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let sentences = part_of(&reply.json(), 1)["sentences"].clone();
    assert_eq!(sentences[0]["start_ms"], 5_000);
    assert_eq!(sentences[0]["end_ms"], 12_000);
    assert_eq!(sentences[1]["start_ms"], 12_000);
    assert_eq!(sentences[1]["end_ms"], 3_787_000);
    assert!(
        sentences[2].get("start_ms").is_none(),
        "the last sentence has no mark"
    );
    assert_eq!(sentences[0]["words"].as_array().unwrap().len(), 3);

    let fx = finished(&[2, 3, 4], &[1]).await;
    let odd = "0:10\nfirst\n0:10\nsecond\n0:04\nthird\n0:20\nfourth";
    let reply = edit(&fx, "W/\"0\"", &paste(1, odd)).await;
    assert_eq!(
        reply.status,
        200,
        "equal or out of order times are no error: {}",
        reply.text()
    );
    let sentences = part_of(&reply.json(), 1)["sentences"].clone();
    assert_eq!(sentences[0]["start_ms"], 10_000);
    for later in [1, 2, 3] {
        assert!(sentences[later].get("start_ms").is_none(), "{later}");
    }
}

#[tokio::test]
async fn f01_r24_paste_refusals() {
    let fx = finished(&[2, 3, 4], &[1]).await;
    let on_audio = edit(&fx, "W/\"0\"", &paste(2, "Hello there.")).await;
    assert_eq!(on_audio.status, 422, "{}", on_audio.text());
    assert_eq!(on_audio.json()["errors"][0]["field"], "ops[0].part");
    assert_eq!(on_audio.json()["errors"][0]["code"], "NOT_EMBEDDED");
    let no_embed = finished(&[1, 2, 3, 4], &[]).await;
    let reply = edit(&no_embed, "W/\"0\"", &paste(1, "Hello there.")).await;
    assert_eq!(reply.json()["errors"][0]["code"], "NOT_EMBEDDED");
    let both = finished(&[1, 2, 3, 4], &[1]).await;
    let reply = edit(&both, "W/\"0\"", &paste(1, "Hello there.")).await;
    assert_eq!(
        reply.json()["errors"][0]["code"],
        "NOT_EMBEDDED",
        "an audio file wins"
    );

    for (text, code) in [
        ("  \n ".to_owned(), "INVALID"),
        ("a".repeat(200_001), "TOO_LARGE"),
        ("Yes. ".repeat(2_001), "TOO_LARGE"),
    ] {
        let reply = edit(&fx, "W/\"0\"", &paste(1, &text)).await;
        assert_eq!(reply.status, 422, "{code}");
        assert_eq!(reply.json()["errors"][0]["field"], "ops[0].text");
        assert_eq!(reply.json()["errors"][0]["code"], code);
    }
    let big = "Yes. ".repeat(2_000);
    let reply = edit(&fx, "W/\"0\"", &paste(1, &big)).await;
    assert_eq!(reply.status, 200, "2000 sentences are allowed");

    let fx = finished(&[2, 3, 4], &[1]).await;
    let stale = edit(&fx, "W/\"7\"", &paste(1, "Hello there.")).await;
    assert_eq!(stale.status, 412);
    let stranger = edit_as(
        &fx,
        Caller::new(),
        "W/\"0\"",
        Uuid::now_v7(),
        &paste(1, "Hello."),
    )
    .await;
    let unknown = fx
        .api
        .send(
            fx.api.as_user(
                patch(&format!("/api/v1/sections/{}/transcript", Uuid::now_v7()))
                    .header("If-Match", "W/\"0\"")
                    .fresh_key()
                    .json(&json!({"ops": paste(1, "Hello.")})),
                fx.owner,
            ),
        )
        .await;
    assert_eq!(stranger.status, 404);
    assert_eq!(stranger.without_trace(), unknown.without_trace());

    let key = Uuid::now_v7();
    let first = edit_as(&fx, fx.owner, "W/\"0\"", key, &paste(1, "One. Two.")).await;
    let second = edit_as(&fx, fx.owner, "W/\"0\"", key, &paste(1, "One. Two.")).await;
    assert_eq!(first.status, 200);
    assert_eq!(second.status, 200);
    assert_eq!(
        first.text(),
        second.text(),
        "the same key gives the same answer"
    );
    let revision: i32 = sqlx::query_scalar(
        "SELECT revision FROM transcripts WHERE section_version_id = $1 AND source = 'user'",
    )
    .bind(fx.version_id)
    .fetch_one(&fx.api.db.pool)
    .await
    .unwrap();
    assert_eq!(revision, 2, "one step, not two");
}

#[tokio::test]
async fn f01_r33_marks_by_hand() {
    let fx = finished(&[2, 3, 4], &[1]).await;
    let pasted = edit(&fx, "W/\"0\"", &paste(1, "Good morning. Please sit down.")).await;
    assert_eq!(pasted.status, 200, "{}", pasted.text());
    let before = learner(&fx, false).await;
    assert_eq!(
        before.status,
        404,
        "no mark yet, nothing to serve: {}",
        before.text()
    );
    assert_eq!(before.code(), "NO_TRANSCRIPT");

    let set = edit(
        &fx,
        &revision_of(&pasted),
        &json!([{"op": "set_sentence_time", "part": 1, "seq": 1, "start_ms": 65_000, "end_ms": 70_500}]),
    )
    .await;
    assert_eq!(set.status, 200, "{}", set.text());
    let shown = part_of(&set.json(), 1)["sentences"][1].clone();
    assert_eq!(
        (shown["start_ms"].clone(), shown["end_ms"].clone()),
        (json!(65_000), json!(70_500))
    );
    assert_eq!(shown["words"].as_array().unwrap().len(), 3);
    let served = learner(&fx, false).await;
    assert_eq!(served.status, 200, "{}", served.text());
    let sentences = served.json()["sentences"].clone();
    assert_eq!(sentences.as_array().unwrap().len(), 1);
    assert_eq!(sentences[0]["text"], "Please sit down.");
    assert_eq!(
        (
            sentences[0]["start_ms"].clone(),
            sentences[0]["end_ms"].clone()
        ),
        (json!(65_000), json!(70_500)),
        "the video time is the play time"
    );
    assert_eq!(sentences[0]["words"][0]["start_ms"], 65_000);

    let cleared = edit(
        &fx,
        &revision_of(&set),
        &json!([{"op": "clear_sentence_time", "part": 1, "seq": 1}]),
    )
    .await;
    assert_eq!(cleared.status, 200, "{}", cleared.text());
    assert!(
        part_of(&cleared.json(), 1)["sentences"][1]
            .get("start_ms")
            .is_none()
    );
    assert_eq!(learner(&fx, false).await.status, 404);

    let revision = revision_of(&cleared);
    for (start, end, field) in [
        (5_000, 5_000, "ops[0].end_ms"),
        (6_000, 5_000, "ops[0].end_ms"),
        (-1, 5_000, "ops[0].start_ms"),
        (1_000, 21_600_001, "ops[0].end_ms"),
    ] {
        let bad = edit(
            &fx,
            &revision,
            &json!([{"op": "set_sentence_time", "part": 1, "seq": 0, "start_ms": start, "end_ms": end}]),
        )
        .await;
        assert_eq!(bad.status, 422, "{start}..{end}: {}", bad.text());
        assert_eq!(bad.json()["errors"][0]["field"], field);
        assert_eq!(bad.json()["errors"][0]["code"], "OUT_OF_RANGE");
    }
    let edge = edit(
        &fx,
        &revision,
        &json!([{"op": "set_sentence_time", "part": 1, "seq": 0, "start_ms": 0, "end_ms": 21_600_000}]),
    )
    .await;
    assert_eq!(
        edge.status,
        200,
        "six hours exactly is allowed: {}",
        edge.text()
    );

    let on_audio = edit(
        &fx,
        &revision_of(&edge),
        &json!([{"op": "set_sentence_time", "part": 2, "seq": 0, "start_ms": 1, "end_ms": 2}]),
    )
    .await;
    assert_eq!(on_audio.json()["errors"][0]["code"], "NOT_EMBEDDED");
}

#[tokio::test]
async fn f01_r33_internal_transcript_has_the_embed_not_a_link() {
    let fx = finished(&[2, 3, 4], &[1]).await;
    let pasted = edit(
        &fx,
        "W/\"0\"",
        &paste(1, "0:05\nGood morning\n0:09\nPlease sit"),
    )
    .await;
    assert_eq!(pasted.status, 200, "{}", pasted.text());
    let reply = learner(&fx, true).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(
        body["embeds"],
        json!([{"part": 1, "embed": {"provider": "youtube", "video_id": VIDEO}}])
    );
    let parts: Vec<i64> = body["audio"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["part"].as_i64().unwrap())
        .collect();
    assert_eq!(parts, [2, 3, 4], "no audio link for the part with a video");
    let quiet = learner(&fx, false).await.json();
    assert_eq!(quiet["audio"], json!([]));
    assert_eq!(quiet["embeds"].as_array().unwrap().len(), 1);
    assert_eq!(quiet["sentences"][0]["start_ms"], 5_000);
    assert_eq!(quiet["sentences"][0]["end_ms"], 9_000);
}
