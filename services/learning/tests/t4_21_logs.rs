#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process. The bands
//! of a learner, the dates of their plan, and the words and meanings of a listening session stay
//! out of the log.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use learning::content::{LessonSource, ListeningPart};
use learning::dictionary::Source;
use learning::identity::Bands;
use learning::identity::fake::FakeIdentity;
use learning::practice::AttemptSummary;
use serde_json::json;
use support::Api;
use support::daily::{VN, new_key};
use support::dictionary::load;
use time::macros::date;
use tracing_subscriber::fmt::MakeWriter;
use uuid::Uuid;

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f10_r12_logs_hold_no_band_keyword_or_meaning() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .without_time()
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = Api::new().await;
    let entry = json!({"word": "secretkeyword", "pos": "noun", "lang_code": "en",
                       "senses": [{"glosses": ["secretmeaning of it"]}]});
    load(
        &api.db.pool,
        Source::EnWiktionary,
        format!("{entry}\n").as_bytes(),
        api.now(),
    )
    .await
    .unwrap();
    let mut profile = FakeIdentity::profile_of(1, VN, 20);
    profile.current_band = Bands {
        overall: Some(3.5),
        listening: None,
    };
    profile.target_band = Bands {
        overall: Some(8.5),
        listening: None,
    };
    profile.chosen_minutes = false;
    profile.exam_date = Some(date!(2031 - 07 - 19));
    api.identity.answer(profile);

    let user = Uuid::now_v7();
    let lesson = ListeningPart {
        test_id: Uuid::now_v7(),
        section_id: Uuid::now_v7(),
        version_id: Uuid::now_v7(),
        source: LessonSource::Own,
        level: None,
        has_transcript: true,
        done: false,
        created_at: api.now(),
        number: None,
    };
    api.content.add_part(user, 1, lesson.clone());
    api.content
        .set_sentences(lesson.section_id, &["A secretkeyword secretsentence."]);
    let started = api
        .post_as(
            user,
            "/api/v1/guided-sessions",
            &json!({"skill": "listening"}),
            Some(&new_key()),
        )
        .await;
    assert_eq!(started.status, 201, "{}", started.text());
    assert!(started.text().contains("secretmeaning"));
    let path = format!(
        "/api/v1/guided-sessions/{}",
        started.json()["session_id"].as_str().unwrap()
    );
    let attempt_id = Uuid::now_v7();
    api.practice.serve_summary(
        user,
        AttemptSummary {
            attempt_id,
            mode: "practice".to_owned(),
            skill: "listening".to_owned(),
            state: "practicing".to_owned(),
            section_id: lesson.section_id,
        },
    );
    let changed = api
        .call_as(
            "PATCH",
            user,
            &path,
            Some(&json!({"attempt_id": attempt_id, "position_ms": 4_242_424})),
            &[("If-Match", "\"1\""), ("Idempotency-Key", &new_key())],
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    let saved = api
        .put_as(
            user,
            "/api/v1/study-plan",
            &json!({"sessions_per_week": 3, "minutes": 137, "target_date": "2032-11-23"}),
            Some(&new_key()),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    api.identity.down(true);
    let other = Uuid::now_v7();
    assert_eq!(api.get_as(other, "/api/v1/study-plan").await.status, 200);

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_lowercase();
    assert!(
        log.contains("identity gave no profile"),
        "the check saw no log:\n{log}"
    );
    for marker in [
        "secretkeyword",
        "secretmeaning",
        "secretsentence",
        "4242424",
        "2031-07-19",
        "2032-11-23",
    ] {
        assert!(!log.contains(marker), "the log holds {marker}:\n{log}");
    }
    for id in [user, other] {
        assert!(!log.contains(&id.to_string()), "the log holds a user id");
    }
}
