#![cfg(test)]

use crate::support;

use content::domain::tree::Evidence;
use serde_json::{Value, json};
use support::{Api, Caller, Reply, SeedTest, TreeSpec, get, listening_content};
use uuid::Uuid;

struct Fixture {
    api: Api,
    owner: Caller,
    version_id: Uuid,
}

fn evidence(text: &str, marks: Option<(i32, i32)>) -> Evidence {
    Evidence {
        text: text.to_owned(),
        start_ms: marks.map(|(start, _)| start),
        end_ms: marks.map(|(_, end)| end),
        align_score: None,
        page_number: None,
        bbox: None,
        sentence_seqs: Vec::new(),
    }
}

/// Part 1 has one 100 s file, a cut of the first 5 s and a 10 s silence at 60 s; part 2 has no
/// audio. Question 5 has no answer but has evidence.
async fn fixture() -> Fixture {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let spec = TreeSpec {
        unanswered: vec![5],
        audio_parts: vec![],
        ..TreeSpec::default()
    };
    let mut tree = listening_content(&spec, &[]);
    for group in &mut tree.groups {
        for question in &mut group.questions {
            question.evidence = match question.number {
                1 => Some(evidence("one", Some((10_000, 14_000)))),
                2 => Some(evidence("two", Some((70_000, 72_000)))),
                3 => Some(evidence("three", Some((1_000, 4_000)))),
                4 => Some(evidence("four", None)),
                5 => Some(evidence("five", Some((20_000, 21_000)))),
                11 => Some(evidence("eleven", Some((1_000, 2_000)))),
                _ => None,
            };
        }
    }
    let seeded = api
        .seed_content(
            owner.user_id,
            &SeedTest::new("Evidence", &spec),
            &tree,
            vec![],
        )
        .await;
    let file = api.db.insert_audio_file(owner.user_id, "part.wav").await;
    sqlx::query(
        "INSERT INTO section_audio (section_version_id, part, position, file_id, duration_ms) \
         VALUES ($1, 1, 1, $2, 100000)",
    )
    .bind(seeded.version_id)
    .bind(file)
    .execute(&api.db.pool)
    .await
    .unwrap();
    for (seq, kind, start, end, at, duration) in [
        (1, "cut", Some(5_000), Some(100_000), None, None),
        (2, "silence", None, None, Some(60_000), Some(10_000)),
    ] {
        sqlx::query(
            "INSERT INTO audio_edits (id, section_version_id, part, seq, kind, start_ms, end_ms, \
             at_ms, duration_ms, created_at) VALUES ($1, $2, 1, $3, $4, $5, $6, $7, $8, now())",
        )
        .bind(Uuid::now_v7())
        .bind(seeded.version_id)
        .bind(seq)
        .bind(kind)
        .bind(start)
        .bind(end)
        .bind(at)
        .bind(duration)
        .execute(&api.db.pool)
        .await
        .unwrap();
    }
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
    Fixture {
        api,
        owner,
        version_id: seeded.version_id,
    }
}

async fn ask(fx: &Fixture, user: Uuid) -> Reply {
    let path = format!(
        "/internal/v1/versions/{}/answers?user_id={user}",
        fx.version_id
    );
    fx.api.send(fx.api.as_service(get(&path), "practice")).await
}

fn item(body: &Value, number: i64) -> Option<&Value> {
    body["items"]
        .as_array()?
        .iter()
        .find(|item| item["number"] == number)
}

#[tokio::test]
async fn f02_r10_answers_carry_evidence() {
    let fx = fixture().await;
    let reply = ask(&fx, fx.owner.user_id).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    // The cut of 5 s moves the first mark; the silence of 10 s moves the second.
    assert_eq!(
        item(&body, 1).unwrap()["evidence"],
        json!({"text": "one", "start_ms": 5_000, "end_ms": 9_000})
    );
    assert_eq!(
        item(&body, 2).unwrap()["evidence"],
        json!({"text": "two", "start_ms": 75_000, "end_ms": 77_000})
    );
    // Cut away entirely, no marks, and a part without audio: the text only.
    assert_eq!(
        item(&body, 3).unwrap()["evidence"],
        json!({"text": "three"})
    );
    assert_eq!(item(&body, 4).unwrap()["evidence"], json!({"text": "four"}));
    assert_eq!(
        item(&body, 11).unwrap()["evidence"],
        json!({"text": "eleven"})
    );
    // No evidence, no key; a question with no answer has no item at all.
    assert!(item(&body, 6).unwrap().get("evidence").is_none());
    assert!(item(&body, 5).is_none());
}

#[tokio::test]
async fn f02_r10_answers_evidence_is_for_the_readable_version_only() {
    let fx = fixture().await;
    let stranger = ask(&fx, Uuid::now_v7()).await;
    assert_eq!(stranger.status, 404);
    assert!(!stranger.text().contains("evidence"));
}
