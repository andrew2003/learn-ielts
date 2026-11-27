#![cfg(test)]

mod support;

use practice::domain::state::{Event, State, SubmitReason};
use practice::store::attempts::{self, ApplyError};
use sqlx::PgPool;
use support::{Api, Caller};
use time::OffsetDateTime;
use uuid::Uuid;

const EVENTS: [Event; 10] = [
    Event::SoundCheckPassed,
    Event::AudioReady,
    Event::ExamStarted,
    Event::AudioEnded,
    Event::Interrupt,
    Event::Resume,
    Event::Submit(SubmitReason::User),
    Event::Submit(SubmitReason::Timeout),
    Event::Expire,
    Event::Grade,
];

#[derive(sqlx::FromRow)]
struct Times {
    created_at: OffsetDateTime,
    sound_check_passed_at: Option<OffsetDateTime>,
    audio_ready_at: Option<OffsetDateTime>,
    started_at: Option<OffsetDateTime>,
    audio_ended_at: Option<OffsetDateTime>,
    submitted_at: Option<OffsetDateTime>,
    graded_at: Option<OffsetDateTime>,
    submit_reason: Option<String>,
    state: String,
}

async fn fresh(api: &Api) -> Uuid {
    let created = api.open_exam(Caller::new()).await;
    Uuid::parse_str(created["id"].as_str().unwrap()).unwrap()
}

async fn apply(
    pool: &PgPool,
    id: Uuid,
    event: Event,
    at: OffsetDateTime,
) -> Result<State, ApplyError> {
    let mut tx = pool.begin().await.unwrap();
    let result = attempts::apply_event(&mut tx, id, event, at).await;
    match result {
        Ok(state) => {
            tx.commit().await.unwrap();
            Ok(state)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn transitions(pool: &PgPool, id: Uuid) -> Vec<(i32, String, String, String)> {
    sqlx::query_as(
        "SELECT seq, from_state, to_state, event FROM attempt_transitions \
         WHERE attempt_id = $1 ORDER BY seq",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn ready(api: &Api, id: Uuid) {
    let now = api.now();
    apply(&api.db.pool, id, Event::SoundCheckPassed, now)
        .await
        .unwrap();
    apply(&api.db.pool, id, Event::AudioReady, now)
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn t1_51_times_are_stored() {
    let api = Api::new().await;
    let id = fresh(&api).await;
    let pool = &api.db.pool;
    let mut at = Vec::new();
    for (event, expect) in [
        (Event::SoundCheckPassed, State::SoundCheck),
        (Event::AudioReady, State::SoundCheck),
        (Event::ExamStarted, State::Listening),
        (Event::AudioEnded, State::Review2Min),
        (Event::Submit(SubmitReason::User), State::Submitted),
        (Event::Grade, State::Graded),
    ] {
        api.clock.advance(10);
        at.push(api.now());
        assert_eq!(apply(pool, id, event, api.now()).await.unwrap(), expect);
    }
    let row: Times = sqlx::query_as(
        "SELECT created_at, sound_check_passed_at, audio_ready_at, started_at, audio_ended_at, \
         submitted_at, graded_at, submit_reason, state FROM attempts WHERE id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap();
    let times = [
        row.sound_check_passed_at,
        row.audio_ready_at,
        row.started_at,
        row.audio_ended_at,
        row.submitted_at,
        row.graded_at,
    ];
    for (stored, expected) in times.iter().zip(&at) {
        let stored = stored.expect("a time was stored");
        assert!((stored - *expected).abs() < time::Duration::milliseconds(1));
    }
    assert!(row.created_at <= times[0].unwrap());
    assert!(times.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(row.submit_reason.as_deref(), Some("user"));
    assert_eq!(row.state, "graded");
    let log = transitions(pool, id).await;
    assert_eq!(
        log.iter().map(|line| line.0).collect::<Vec<_>>(),
        (1..=7).collect::<Vec<_>>()
    );
    assert_eq!(
        (log[0].1.as_str(), log[0].2.as_str(), log[0].3.as_str()),
        ("created", "sound_check", "create")
    );
    assert_eq!(log[6].2, "graded");
}

#[tokio::test(flavor = "multi_thread")]
async fn f03_r09_a_repeated_check_keeps_the_first_time_and_the_exam_waits_for_both() {
    let api = Api::new().await;
    let id = fresh(&api).await;
    let pool = &api.db.pool;
    let first = api.now();
    apply(pool, id, Event::SoundCheckPassed, first)
        .await
        .unwrap();
    assert!(matches!(
        apply(pool, id, Event::ExamStarted, first).await,
        Err(ApplyError::Invalid(_))
    ));
    api.clock.advance(30);
    apply(pool, id, Event::SoundCheckPassed, api.now())
        .await
        .unwrap();
    let stored: OffsetDateTime =
        sqlx::query_scalar("SELECT sound_check_passed_at FROM attempts WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert!((stored - first).abs() < time::Duration::milliseconds(1));
    assert!(matches!(
        apply(pool, id, Event::ExamStarted, first).await,
        Err(ApplyError::Invalid(_))
    ));
    apply(pool, id, Event::AudioReady, first).await.unwrap();
    assert_eq!(
        apply(pool, id, Event::ExamStarted, first).await.unwrap(),
        State::Listening
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r09_interrupt_returns_to_the_state_it_left() {
    let api = Api::new().await;
    let id = fresh(&api).await;
    let pool = &api.db.pool;
    ready(&api, id).await;
    let now = api.now();
    apply(pool, id, Event::ExamStarted, now).await.unwrap();
    apply(pool, id, Event::AudioEnded, now).await.unwrap();
    assert_eq!(
        apply(pool, id, Event::Interrupt, now).await.unwrap(),
        State::Interrupted
    );
    let resume: Option<String> =
        sqlx::query_scalar("SELECT resume_state FROM attempts WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(resume.as_deref(), Some("review_2min"));
    assert_eq!(
        apply(pool, id, Event::Resume, now).await.unwrap(),
        State::Review2Min
    );
    assert!(matches!(
        apply(pool, id, Event::Resume, now).await,
        Err(ApplyError::Invalid(_))
    ));
    let resume: Option<String> =
        sqlx::query_scalar("SELECT resume_state FROM attempts WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(resume, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r10_wrong_event_after_submit_is_blocked_and_nothing_changes() {
    let api = Api::new().await;
    let id = fresh(&api).await;
    let pool = &api.db.pool;
    ready(&api, id).await;
    let now = api.now();
    apply(pool, id, Event::ExamStarted, now).await.unwrap();
    apply(pool, id, Event::Submit(SubmitReason::User), now)
        .await
        .unwrap();
    let before_log = transitions(pool, id).await;
    let before_row: String =
        sqlx::query_scalar("SELECT row_to_json(a)::text FROM attempts a WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    for event in EVENTS.into_iter().filter(|event| *event != Event::Grade) {
        assert!(
            matches!(
                apply(pool, id, event, now).await,
                Err(ApplyError::Invalid(_))
            ),
            "{event:?}"
        );
    }
    assert_eq!(transitions(pool, id).await, before_log);
    let after_row: String =
        sqlx::query_scalar("SELECT row_to_json(a)::text FROM attempts a WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(after_row, before_row);
    apply(pool, id, Event::Grade, now).await.unwrap();
    for event in EVENTS {
        assert!(
            matches!(
                apply(pool, id, event, now).await,
                Err(ApplyError::Invalid(_))
            ),
            "graded {event:?}"
        );
    }
    assert!(matches!(
        apply(pool, Uuid::now_v7(), Event::Grade, now).await,
        Err(ApplyError::NotFound)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn f02_r09_two_events_at_once_leave_one_valid_state() {
    let api = Api::new().await;
    let id = fresh(&api).await;
    ready(&api, id).await;
    let pool = api.db.pool.clone();
    let now = api.now();
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let pool = pool.clone();
            tokio::spawn(async move { apply(&pool, id, Event::ExamStarted, now).await })
        })
        .collect();
    let mut ok = 0;
    let mut invalid = 0;
    for handle in handles {
        match handle.await.unwrap() {
            Ok(State::Listening) => ok += 1,
            Err(ApplyError::Invalid(_)) => invalid += 1,
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!((ok, invalid), (1, 1));
    let started: Vec<_> = transitions(&pool, id)
        .await
        .into_iter()
        .filter(|line| line.3 == "exam_started")
        .collect();
    assert_eq!(started.len(), 1);
    let state: String = sqlx::query_scalar("SELECT state FROM attempts WHERE id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(state, "listening");
    let numbers: Vec<i32> = transitions(&pool, id)
        .await
        .iter()
        .map(|line| line.0)
        .collect();
    assert_eq!(
        numbers,
        (1..=i32::try_from(numbers.len()).unwrap()).collect::<Vec<_>>()
    );
}
