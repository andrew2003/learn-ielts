//! Saving dictation results and the level that follows (F03-R02, F03-R13, F03-R21).

#![cfg(test)]

use crate::support;

use learning::content::{ContentError, SectionTranscript, TranscriptSentence};
use serde_json::{Value, json};
use support::Api;
use uuid::Uuid;

const PATH: &str = "/api/v1/listening/dictations";

struct Setup {
    api: Api,
    user: Uuid,
    section: Uuid,
    sentence: Uuid,
}

async fn setup() -> Setup {
    let api = Api::new().await;
    let section = Uuid::now_v7();
    let sentence = Uuid::now_v7();
    api.content.answer(Ok(SectionTranscript {
        section_id: section,
        audio: vec![],
        sentences: vec![TranscriptSentence {
            id: sentence,
            part: 1,
            index: 0,
            text: "The library opens at nine.".to_owned(),
            speaker: None,
            start_ms: 0,
            end_ms: 1000,
            question_numbers: vec![],
            words: vec![],
        }],
    }));
    Setup {
        api,
        user: Uuid::now_v7(),
        section,
        sentence,
    }
}

impl Setup {
    fn body(&self, op_id: Uuid, level: &str, ratio: f64) -> Value {
        let correct = (ratio * 10_000.0).round() as i64;
        json!({
            "op_id": op_id,
            "section_id": self.section,
            "sentence_id": self.sentence,
            "level": level,
            "input": "SECRETTYPED the library opens",
            "score": {"total": 10_000, "correct": correct, "missing": 0, "extra": 0,
                "misspelled": 0, "wrong_form": 0, "ratio": ratio},
            "hints_used": 0,
            "duration_ms": 4000,
        })
    }

    async fn send(&self, level: &str, ratio: f64) -> Value {
        let reply = self
            .api
            .post_as(
                self.user,
                PATH,
                &self.body(Uuid::now_v7(), level, ratio),
                Some(&Uuid::now_v7().to_string()),
            )
            .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        reply.json()
    }

    async fn run(&self, level: &str, ratios: &[f64]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for ratio in ratios {
            let answer = self.send(level, *ratio).await;
            out.push((
                answer["next_level"].as_str().unwrap().to_owned(),
                answer["change"].as_str().unwrap().to_owned(),
            ));
        }
        out
    }

    async fn rows(&self) -> i64 {
        self.api
            .db
            .count("SELECT count(*) FROM dictation_results")
            .await
    }
}

fn pair(level: &str, change: &str) -> (String, String) {
    (level.to_owned(), change.to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r21_level_goes_up_after_three_good_in_a_row() {
    let s = setup().await;
    let r = s.run("words", &[0.9, 0.86, 0.85, 0.9]).await;
    assert_eq!(r[0], pair("words", "keep"));
    assert_eq!(r[1], pair("words", "keep"));
    assert_eq!(r[2], pair("half", "raise"));
    assert_eq!(r[3], pair("half", "keep"), "the count restarted");
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r21_level_goes_down_after_two_poor_in_a_row() {
    let s = setup().await;
    s.run("words", &[0.9, 0.9, 0.9]).await;
    let r = s.run("half", &[0.4, 0.49]).await;
    assert_eq!(r[1], pair("words", "lower"));

    let s = setup().await;
    s.run("words", &[0.9, 0.9, 0.9]).await;
    let r = s.run("half", &[0.4, 0.6, 0.4]).await;
    assert!(r.iter().all(|r| *r == pair("half", "keep")));
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r21_the_middle_band_resets_both_streaks() {
    let s = setup().await;
    let r = s.run("words", &[0.9, 0.9, 0.7, 0.9, 0.9, 0.9]).await;
    assert_eq!(r[4], pair("words", "keep"));
    assert_eq!(r[5], pair("half", "raise"));

    let s = setup().await;
    let r = s.run("words", &[0.8499, 0.8499, 0.8499]).await;
    assert_eq!(r[2], pair("words", "keep"));

    let s = setup().await;
    s.run("words", &[0.9, 0.9, 0.9]).await;
    let r = s.run("half", &[0.50, 0.50]).await;
    assert_eq!(r[1], pair("half", "keep"));
    let r = s.run("half", &[0.4999, 0.4999]).await;
    assert_eq!(r[1], pair("words", "lower"));
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r21_edges_keep() {
    let s = setup().await;
    s.run("words", &[0.9; 3]).await;
    s.run("half", &[0.9; 3]).await;
    let r = s.run("full", &[1.0; 3]).await;
    assert_eq!(r[2], pair("full", "keep"));

    let s = setup().await;
    let r = s.run("words", &[0.1, 0.1]).await;
    assert_eq!(r[1], pair("words", "keep"));
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r13_other_level_does_not_move_the_counters() {
    let s = setup().await;
    let r = s.run("half", &[0.95, 0.95, 0.95]).await;
    assert!(r.iter().all(|r| *r == pair("words", "keep")));
    assert_eq!(s.rows().await, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r02_same_result_twice_counts_once() {
    let s = setup().await;
    let op = Uuid::now_v7();
    let key = Uuid::now_v7().to_string();
    let body = s.body(op, "words", 0.9);
    let first = s.api.post_as(s.user, PATH, &body, Some(&key)).await;
    let second = s.api.post_as(s.user, PATH, &body, Some(&key)).await;
    assert_eq!((first.status, second.status), (200, 200));
    assert_eq!(first.json(), second.json());
    assert_eq!(s.rows().await, 1);
    assert_eq!(
        s.api
            .db
            .count("SELECT up_streak::bigint FROM dictation_state")
            .await,
        1
    );

    let op = Uuid::now_v7();
    let body = s.body(op, "words", 0.9);
    let sends: Vec<_> = (0..10)
        .map(|_| s.api.post_as(s.user, PATH, &body, Some(&key)))
        .collect();
    let replies = futures_util::future::join_all(sends).await;
    assert!(replies.iter().all(|r| r.status == 200));
    assert!(replies.iter().all(|r| r.json() == replies[0].json()));
    assert_eq!(s.rows().await, 2);
    assert_eq!(
        s.api
            .db
            .count("SELECT up_streak::bigint FROM dictation_state")
            .await,
        2
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r02_a_new_op_id_is_a_new_result() {
    let s = setup().await;
    s.send("words", 0.9).await;
    s.send("words", 0.9).await;
    assert_eq!(s.rows().await, 2);
    assert_eq!(
        s.api
            .db
            .count("SELECT up_streak::bigint FROM dictation_state")
            .await,
        2
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r21_score_shape_is_checked() {
    let s = setup().await;
    let key = Uuid::now_v7().to_string();
    let good = s.body(Uuid::now_v7(), "words", 0.5);

    let mut cases: Vec<(&str, Value, &str)> = Vec::new();
    let mut with = |label: &'static str, edit: &dyn Fn(&mut Value), field: &'static str| {
        let mut body = good.clone();
        edit(&mut body);
        cases.push((label, body, field));
    };
    with(
        "correct above total",
        &|b| {
            b["score"] = json!({"total": 7, "correct": 8, "missing": 0, "extra": 0,
                "misspelled": 0, "wrong_form": 0, "ratio": 1});
        },
        "score",
    );
    with(
        "ratio far from 6/7",
        &|b| {
            b["score"] = json!({"total": 7, "correct": 6, "missing": 0, "extra": 0,
                "misspelled": 0, "wrong_form": 0, "ratio": 0.5});
        },
        "score",
    );
    with(
        "parts above total",
        &|b| {
            b["score"] = json!({"total": 7, "correct": 4, "missing": 2, "extra": 0,
                "misspelled": 2, "wrong_form": 0, "ratio": 0.57});
        },
        "score",
    );
    with(
        "total zero",
        &|b| {
            b["score"] = json!({"total": 0, "correct": 0, "missing": 0, "extra": 0,
                "misspelled": 0, "wrong_form": 0, "ratio": 0});
        },
        "score.total",
    );
    with(
        "negative",
        &|b| {
            b["score"]["missing"] = json!(-1);
        },
        "score.missing",
    );
    with("hints 4", &|b| b["hints_used"] = json!(4), "hints_used");
    with(
        "input too long",
        &|b| b["input"] = json!("a".repeat(501)),
        "input",
    );
    with(
        "unknown field",
        &|b| b["user_id"] = json!(Uuid::now_v7()),
        "user_id",
    );
    with("bad level", &|b| b["level"] = json!("hard"), "level");
    with(
        "negative duration",
        &|b| b["duration_ms"] = json!(-5),
        "duration_ms",
    );
    for (label, body, field) in cases {
        let reply = s.api.post_as(s.user, PATH, &body, Some(&key)).await;
        assert_eq!(reply.status, 422, "{label}: {}", reply.text());
        let fields: Vec<String> = reply.json()["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["field"].as_str().unwrap().to_owned())
            .collect();
        assert!(fields.iter().any(|f| f == field), "{label}: {fields:?}");
    }
    let reply = s.api.post_as(s.user, PATH, &good, None).await;
    assert_eq!(reply.status, 400);
    assert_eq!(s.rows().await, 0);
    assert!(s.api.content.asked().is_empty());

    let mut edge = s.body(Uuid::now_v7(), "words", 0.5);
    edge["input"] = json!("a".repeat(500));
    let ok = s.api.post_as(s.user, PATH, &edge, Some(&key)).await;
    assert_eq!(ok.status, 200, "input of 500 characters and the shape pass");
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r02_user_b_cannot_save_into_user_a_section() {
    let s = setup().await;
    let user_b = Uuid::now_v7();
    let op = Uuid::now_v7();
    let key = Uuid::now_v7().to_string();

    s.api.content.answer(Err(ContentError::NotFound));
    let reply = s
        .api
        .post_as(user_b, PATH, &s.body(op, "words", 0.9), Some(&key))
        .await;
    assert_eq!(reply.status, 404);
    assert_eq!(s.rows().await, 0);
    assert_eq!(
        s.api.db.count("SELECT count(*) FROM dictation_state").await,
        0
    );

    s.api.content.answer(Ok(SectionTranscript {
        section_id: s.section,
        audio: vec![],
        sentences: vec![],
    }));
    let reply = s
        .api
        .post_as(s.user, PATH, &s.body(op, "words", 0.9), Some(&key))
        .await;
    assert_eq!(reply.status, 404, "the sentence is not in the section");
    assert_eq!(s.rows().await, 0);

    s.api.content.answer(Err(ContentError::NoTranscript));
    let reply = s
        .api
        .post_as(s.user, PATH, &s.body(op, "words", 0.9), Some(&key))
        .await;
    assert_eq!(reply.status, 404);

    let s2 = setup().await;
    let same_op = Uuid::now_v7();
    let a = s2
        .api
        .post_as(s2.user, PATH, &s2.body(same_op, "words", 0.9), Some(&key))
        .await;
    let b = s2
        .api
        .post_as(
            Uuid::now_v7(),
            PATH,
            &s2.body(same_op, "words", 0.9),
            Some(&key),
        )
        .await;
    assert_eq!((a.status, b.status), (200, 200));
    assert_eq!(s2.rows().await, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r18_dictation_is_locked_during_an_exam() {
    let s = setup().await;
    s.api.practice.open_exam(&[s.section]);
    let reply = s
        .api
        .post_as(
            s.user,
            PATH,
            &s.body(Uuid::now_v7(), "words", 0.9),
            Some(&Uuid::now_v7().to_string()),
        )
        .await;
    assert_eq!(reply.status, 409);
    assert_eq!(reply.code(), "EXAM_IN_PROGRESS");
    assert!(s.api.content.asked().is_empty());
    assert_eq!(s.rows().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r02_content_down_is_503_and_stores_nothing() {
    let s = setup().await;
    s.api.content.answer(Err(ContentError::Unavailable));
    let reply = s
        .api
        .post_as(
            s.user,
            PATH,
            &s.body(Uuid::now_v7(), "words", 0.9),
            Some(&Uuid::now_v7().to_string()),
        )
        .await;
    assert_eq!(reply.status, 503);
    assert_eq!(reply.header("retry-after").as_deref(), Some("5"));
    assert_eq!(s.rows().await, 0);
    assert_eq!(
        s.api.db.count("SELECT count(*) FROM dictation_state").await,
        0
    );
}
