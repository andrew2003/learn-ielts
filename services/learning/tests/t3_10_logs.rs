#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process. Words,
//! sentences, phrases, comments and links of a learner stay out of the log.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use common::events::handle_delivery;
use common::taxonomy::Skill;
use learning::ai_media::fake::{CheckBehaviour, PhraseBehaviour, SpeechBehaviour};
use learning::ai_media::{AiMediaError, Checked, FoundPhrase};
use learning::content::{ContentError, SectionTranscript, TranscriptSentence};
use learning::events::error_recorded::{ERROR_WORDS_CONSUMER, ErrorRecordedHandler};
use learning::practice::{ActiveExam, Evidence, PracticeError};
use learning::store::graded_events::{self, GradedEvent, Kind, Mode};
use serde_json::json;
use support::cards::{CARDS, api, key, post, read, word};
use support::collocations::{COLLOCATIONS, add, answer, items, start, verb_noun};
use support::{attempt_detail, context, delivery, detail_question};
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
async fn f07_r20_logs_carry_no_learner_text() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let api = api().await;
    let user = Uuid::now_v7();
    buffer.0.lock().unwrap().clear();
    // The lock warns when `practice` is silent: the log is known to be working.
    api.practice.answer(Err(PracticeError::Unavailable));
    assert_eq!(api.get_as(Uuid::now_v7(), CARDS).await.status, 200);
    api.practice.answer(Ok(ActiveExam::default()));
    api.clock.advance(600);

    // A keyword the learner did not know, and a word spelt wrong.
    let questions = (1..=2)
        .map(|number| {
            let mut question =
                detail_question(number, false, json!("secretgiven"), &["secretword"]);
            question.evidence = Some(Evidence {
                text: "The secretword stood beside the secretharbour yesterday.".to_owned(),
                start_ms: Some(0),
                end_ms: Some(1_000),
            });
            question
        })
        .collect();
    let detail = attempt_detail(user, Uuid::now_v7(), 1, &[], questions, api.now());
    api.receive(&detail, false).await;
    api.sweep().await;
    let url = format!(
        "/api/v1/attempts/{}/diagnoses/{}",
        detail.attempt_id, detail.questions[0].question_id
    );
    let body = json!({
        "op_id": Uuid::now_v7(), "user_answer": "secretanswer", "replays": 1, "speed": 1.0,
        "keyword_checks": [{"word": "secretharbour", "known": false}], "blank_reason": null,
        "guessed": false, "final_cause": "UNKNOWN_WORD", "duration_ms": 1_000,
    });
    let saved = api.post_as(user, &url, &body, Some(&key())).await;
    assert_eq!(saved.status, 201, "{}", saved.text());
    let error: Uuid = sqlx::query_scalar(
        "SELECT id FROM error_instances WHERE user_id = $1 AND question_id = $2",
    )
    .bind(user)
    .bind(detail.questions[1].question_id)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE error_instances SET cause = 'SPELLING' WHERE id = $1")
        .bind(error)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let payload = json!({
        "error_id": error, "pattern_id": Uuid::now_v7(), "code": "FORM_COMPLETION",
        "cause": "SPELLING", "skill": "listening", "mode": "exam",
    });
    handle_delivery(
        &api.db.pool,
        ERROR_WORDS_CONSUMER,
        &delivery(
            "learning.error.recorded.v1",
            Uuid::now_v7(),
            Some(user),
            &payload,
        ),
        &ErrorRecordedHandler::new(api.state.clock.clone()),
        &context(),
    )
    .await
    .unwrap();
    learning::error_words::run_once(&api.state).await;

    // The sound of a card: made, then `ai-media` cannot give its link.
    api.ai_media.behave_speech(SpeechBehaviour::Ready);
    let card = word(&api, user, "secretsound").await;
    learning::card_audio::run_once(&api.state).await;
    read(&api, user, &card).await;
    api.ai_media.fail_links(Some(AiMediaError::Unavailable));
    read(&api, user, &card).await;

    // A lesson read for phrases.
    let list = b"<Dictionary><Entry><HWD>secretword</HWD><COLLOC>secretpartner</COLLOC></Entry>\
                 </Dictionary>";
    learning::collocation_source::import(&api.db.pool, list.as_slice())
        .await
        .unwrap();
    let section = Uuid::now_v7();
    let event = GradedEvent {
        event_id: Uuid::now_v7(),
        kind: Kind::Graded,
        attempt_id: Uuid::now_v7(),
        user_id: user,
        grade_version: 1,
        correction_id: None,
        skill: Skill::Listening,
        mode: Mode::Practice,
        section_ids: vec![section],
        raw: 0,
        band: None,
        flags: Vec::new(),
        wrong_question_ids: Vec::new(),
        occurred_at: api.now(),
        received_at: api.now(),
    };
    let mut conn = api.db.pool.acquire().await.unwrap();
    graded_events::insert(&mut conn, &event).await.unwrap();
    drop(conn);
    let sentence = Uuid::now_v7();
    api.content.answer(Err(ContentError::Unavailable));
    let suggestions = "/api/v1/collocations/suggestions";
    assert_eq!(api.get_as(user, suggestions).await.status, 200);
    learning::suggestions::run_once(&api.state).await;
    api.content.answer(Ok(SectionTranscript {
        section_id: section,
        audio: Vec::new(),
        sentences: vec![TranscriptSentence {
            id: sentence,
            part: 1,
            index: 0,
            text: "A secretpartner secretword secretlesson.".to_owned(),
            speaker: None,
            start_ms: 0,
            end_ms: 1,
            question_numbers: Vec::new(),
            words: Vec::new(),
        }],
    }));
    api.ai_media
        .behave_phrases(PhraseBehaviour::Done(vec![FoundPhrase {
            phrase: "secretpartner secretword".to_owned(),
            pattern: "noun_noun".to_owned(),
            sentence_id: sentence,
            l1_match: "same".to_owned(),
            meaning_vi: "secretmeaning".to_owned(),
            needs_check: false,
        }]));
    for _ in 0..2 {
        api.clock.advance(3_600);
        learning::suggestions::run_once(&api.state).await;
    }
    let found = api.get_as(user, suggestions).await;
    assert_eq!(
        found.json()["items"][0]["phrase"],
        "secretpartner secretword"
    );

    // A sentence checked.
    add(&api, user, verb_noun("secret progress")).await;
    let session = start(&api, user).await;
    let mut item = items(&session)[0].clone();
    for value in ["", "secret progress", "secret progress"] {
        item = answer(&api, user, &session, &item, value).await["next"].clone();
    }
    answer(
        &api,
        user,
        &session,
        &item,
        "My secret progress secretsentence.",
    )
    .await;
    api.ai_media
        .behave_check(CheckBehaviour::Create(AiMediaError::Unavailable));
    learning::sentence_checks::run_once(&api.state).await;
    api.ai_media.behave_check(CheckBehaviour::Done(Checked {
        verdict: "correct".to_owned(),
        comment_vi: "secretcomment".to_owned(),
        comment_en: "secretcomment".to_owned(),
        suggestion: Some("secretsuggestion".to_owned()),
    }));
    for _ in 0..2 {
        api.clock.advance(3_600);
        learning::sentence_checks::run_once(&api.state).await;
    }
    assert_eq!(api.ai_media.check_jobs().len(), 1);
    assert_eq!(api.get_as(user, COLLOCATIONS).await.status, 200);
    post(&api, user, COLLOCATIONS, &verb_noun("secret progress")).await;

    let log = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_lowercase();
    assert!(log.contains("practice did not answer"));
    assert!(log.contains("cannot get the sound links"));
    assert!(!log.contains("secret"), "the log holds learner text");
    assert!(!log.contains("media.test"), "the log holds a link");
}
