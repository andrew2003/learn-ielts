//! The grammar store: map, lesson versions, exercises, mastery (F08-R01 to R04, R11, R12).

#![cfg(test)]

use crate::support::Db;

use learning::grammar::{ExerciseKind, ExerciseState, LessonState, Mastery, Origin};
use learning::store::grammar::{
    ExerciseInserted, GrammarError, Inserted, NewExercise, NewLesson, NewResult, NewTopic,
    PutMastery, Release, active_exercises, active_exercises_with_keys, insert_exercise,
    insert_lesson, mastery, move_lesson, published_lesson, put_mastery, recent_results,
    record_review_result, set_exercise_state, topic_map, upsert_topic,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::macros::{date, datetime};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const NOW: OffsetDateTime = datetime!(2026-12-18 09:00 UTC);

async fn topic(pool: &PgPool, code: &str, position: i32) -> Result<(), GrammarError> {
    let level: i16 = code[3..4].parse().unwrap();
    let codes = vec!["ART-01".to_owned()];
    let mut conn = pool.acquire().await.unwrap();
    upsert_topic(
        &mut conn,
        &NewTopic {
            code,
            level,
            position,
            title_vi: "Title vi",
            title_en: "Title",
            error_codes: &codes,
            prerequisites: &[],
        },
        NOW,
    )
    .await
}

async fn lesson(pool: &PgPool, code: &str, version: i32) {
    let mut conn = pool.acquire().await.unwrap();
    let content = json!({"title": {"vi": "a", "en": "b"}, "version": version});
    let stored = insert_lesson(
        &mut conn,
        &NewLesson {
            topic_code: code,
            version,
            origin: Origin::AiChecked,
            content: &content,
        },
        NOW,
    )
    .await
    .unwrap();
    assert_eq!(stored, Inserted::Created);
}

async fn go(pool: &PgPool, code: &str, version: i32, to: LessonState) -> Result<(), GrammarError> {
    let mut conn = pool.acquire().await.unwrap();
    move_lesson(&mut conn, code, version, to, NOW, Release::default()).await
}

async fn publish(pool: &PgPool, code: &str, version: i32) {
    go(pool, code, version, LessonState::Checked).await.unwrap();
    go(pool, code, version, LessonState::Published)
        .await
        .unwrap();
}

fn hash(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

async fn exercise(
    pool: &PgPool,
    code: &str,
    version: Option<i32>,
    kind: ExerciseKind,
    n: u8,
    content: &Value,
) -> ExerciseInserted {
    let mut conn = pool.acquire().await.unwrap();
    let hash = hash(n);
    insert_exercise(
        &mut conn,
        &NewExercise {
            exercise_id: Uuid::now_v7(),
            topic_code: code,
            lesson_version: version,
            source_ref: version
                .map(|_| "ref")
                .map(|_| "GR-1-01-E01")
                .filter(|_| n == 1),
            kind,
            origin: Origin::AiChecked,
            state: ExerciseState::Active,
            error_code: "ART-01",
            content,
            content_hash: &hash,
        },
        NOW,
    )
    .await
    .unwrap()
}

fn plain(text: &str) -> Value {
    json!({"instruction": {"vi": text, "en": text}, "text": "She ___ home."})
}

#[tokio::test]
async fn f08_r04_the_map_lists_every_topic_in_order_with_levels() {
    let db = Db::new().await;
    topic(&db.pool, "GR-2-01", 4).await.unwrap();
    topic(&db.pool, "GR-1-02", 2).await.unwrap();
    topic(&db.pool, "GR-3-01", 6).await.unwrap();
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    topic(&db.pool, "GR-2-02", 5).await.unwrap();
    topic(&db.pool, "GR-1-03", 3).await.unwrap();
    lesson(&db.pool, "GR-1-01", 1).await;
    publish(&db.pool, "GR-1-01", 1).await;

    let mut conn = db.pool.acquire().await.unwrap();
    let map = topic_map(&mut conn, Uuid::now_v7()).await.unwrap();
    let codes: Vec<_> = map.iter().map(|t| t.code.as_str()).collect();
    assert_eq!(
        codes,
        [
            "GR-1-01", "GR-1-02", "GR-1-03", "GR-2-01", "GR-2-02", "GR-3-01"
        ]
    );
    let levels: Vec<_> = map.iter().map(|t| t.level).collect();
    assert_eq!(levels, [1, 1, 1, 2, 2, 3]);
    assert!(map[0].available);
    assert!(map[1..].iter().all(|t| !t.available));
    assert!(map.iter().all(|t| t.mastery.is_none()));
}

#[tokio::test]
async fn f08_r04_topic_code_and_level_must_agree() {
    let db = Db::new().await;
    let codes = vec!["ART-01".to_owned()];
    let mut conn = db.pool.acquire().await.unwrap();
    let try_topic = |code: &'static str, level: i16, error_codes: Vec<String>| {
        let codes = error_codes;
        let pool = db.pool.clone();
        async move {
            let mut conn = pool.acquire().await.unwrap();
            upsert_topic(
                &mut conn,
                &NewTopic {
                    code,
                    level,
                    position: 9,
                    title_vi: "a",
                    title_en: "b",
                    error_codes: &codes,
                    prerequisites: &[],
                },
                NOW,
            )
            .await
        }
    };
    assert!(matches!(
        try_topic("GR-2-04", 3, codes.clone()).await,
        Err(GrammarError::Rejected)
    ));
    assert!(matches!(
        try_topic("GR-9-04", 9, codes.clone()).await,
        Err(GrammarError::Rejected)
    ));
    assert!(matches!(
        try_topic("gr-1-04", 1, codes.clone()).await,
        Err(GrammarError::Rejected)
    ));
    assert!(matches!(
        try_topic("GR-1-04", 1, vec![]).await,
        Err(GrammarError::Rejected)
    ));
    assert!(matches!(
        try_topic("GR-1-04", 1, vec!["art-1".to_owned()]).await,
        Err(GrammarError::Rejected)
    ));
    assert!(
        topic_map(&mut conn, Uuid::now_v7())
            .await
            .unwrap()
            .is_empty()
    );

    topic(&db.pool, "GR-2-04", 9).await.unwrap();
    assert!(matches!(
        try_topic("GR-2-04", 3, codes).await,
        Err(GrammarError::Rejected)
    ));
}

#[tokio::test]
async fn f08_r12_a_draft_or_checked_lesson_is_never_shown() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    lesson(&db.pool, "GR-1-01", 1).await;
    let mut conn = db.pool.acquire().await.unwrap();
    let available = |map: Vec<learning::store::grammar::MapEntry>| map[0].available;

    assert!(
        published_lesson(&mut conn, "GR-1-01")
            .await
            .unwrap()
            .is_none()
    );
    assert!(!available(
        topic_map(&mut conn, Uuid::now_v7()).await.unwrap()
    ));
    drop(conn);
    go(&db.pool, "GR-1-01", 1, LessonState::Checked)
        .await
        .unwrap();
    let mut conn = db.pool.acquire().await.unwrap();
    assert!(
        published_lesson(&mut conn, "GR-1-01")
            .await
            .unwrap()
            .is_none()
    );
    assert!(!available(
        topic_map(&mut conn, Uuid::now_v7()).await.unwrap()
    ));
    drop(conn);
    go(&db.pool, "GR-1-01", 1, LessonState::Published)
        .await
        .unwrap();
    let mut conn = db.pool.acquire().await.unwrap();
    let shown = published_lesson(&mut conn, "GR-1-01")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(shown.version, 1);
    assert_eq!(shown.state, LessonState::Published);
    assert!(available(
        topic_map(&mut conn, Uuid::now_v7()).await.unwrap()
    ));
}

#[tokio::test]
async fn f08_r01_publishing_a_new_version_retires_the_old_one() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    for version in 1..=3 {
        lesson(&db.pool, "GR-1-01", version).await;
    }
    publish(&db.pool, "GR-1-01", 1).await;
    publish(&db.pool, "GR-1-01", 2).await;
    let mut conn = db.pool.acquire().await.unwrap();
    assert_eq!(
        published_lesson(&mut conn, "GR-1-01")
            .await
            .unwrap()
            .unwrap()
            .version,
        2
    );
    let states: Vec<String> = sqlx::query_scalar(
        "SELECT state FROM grammar_lessons WHERE topic_code = 'GR-1-01' ORDER BY version",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(states, ["retired", "published", "draft"]);

    go(&db.pool, "GR-1-01", 3, LessonState::Checked)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        go(&db.pool, "GR-1-01", 3, LessonState::Published),
        go(&db.pool, "GR-1-01", 3, LessonState::Published),
    );
    assert!(
        a.is_ok() ^ b.is_ok(),
        "one wins, the other is an invalid move"
    );
    let published: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grammar_lessons WHERE topic_code = 'GR-1-01' AND state = 'published'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(published, 1);
}

#[tokio::test]
async fn f08_r12_lesson_content_is_frozen_after_draft() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    lesson(&db.pool, "GR-1-01", 1).await;
    let edit = "UPDATE grammar_lessons SET content = content || \
                jsonb_build_object('n', clock_timestamp()::text) WHERE topic_code = 'GR-1-01'";

    sqlx::query(edit).execute(&db.pool).await.unwrap();
    let draft: Value =
        sqlx::query_scalar("SELECT content FROM grammar_lessons WHERE topic_code = 'GR-1-01'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    go(&db.pool, "GR-1-01", 1, LessonState::Checked)
        .await
        .unwrap();
    let error = sqlx::query(edit).execute(&db.pool).await.unwrap_err();
    assert_eq!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23514")
    );
    go(&db.pool, "GR-1-01", 1, LessonState::Published)
        .await
        .unwrap();
    assert!(sqlx::query(edit).execute(&db.pool).await.is_err());
    assert!(
        sqlx::query("DELETE FROM grammar_lessons WHERE topic_code = 'GR-1-01'")
            .execute(&db.pool)
            .await
            .is_err()
    );
    let content: Value =
        sqlx::query_scalar("SELECT content FROM grammar_lessons WHERE topic_code = 'GR-1-01'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(
        content, draft,
        "the draft edit stayed, the later ones did not"
    );
    assert!(content.get("n").is_some());

    lesson(&db.pool, "GR-1-01", 2).await;
    sqlx::query("DELETE FROM grammar_lessons WHERE version = 2")
        .execute(&db.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn f08_r12_a_lesson_cannot_move_backwards() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    for version in 1..=4 {
        lesson(&db.pool, "GR-1-01", version).await;
    }
    publish(&db.pool, "GR-1-01", 1).await;
    assert!(matches!(
        go(&db.pool, "GR-1-01", 1, LessonState::Draft).await,
        Err(GrammarError::InvalidMove)
    ));
    go(&db.pool, "GR-1-01", 1, LessonState::Retired)
        .await
        .unwrap();
    assert!(matches!(
        go(&db.pool, "GR-1-01", 1, LessonState::Published).await,
        Err(GrammarError::InvalidMove)
    ));
    go(&db.pool, "GR-1-01", 2, LessonState::Checked)
        .await
        .unwrap();
    assert!(matches!(
        go(&db.pool, "GR-1-01", 2, LessonState::Draft).await,
        Err(GrammarError::InvalidMove)
    ));
    assert!(matches!(
        go(&db.pool, "GR-1-01", 3, LessonState::Published).await,
        Err(GrammarError::InvalidMove)
    ));
    go(&db.pool, "GR-1-01", 3, LessonState::Retired)
        .await
        .unwrap();
    go(&db.pool, "GR-1-01", 2, LessonState::Retired)
        .await
        .unwrap();
    assert!(matches!(
        go(&db.pool, "GR-1-01", 9, LessonState::Checked).await,
        Err(GrammarError::NotFound)
    ));

    let raw = sqlx::query("UPDATE grammar_lessons SET state = 'draft' WHERE version = 4");
    assert!(
        raw.execute(&db.pool).await.is_ok(),
        "same state is not a move"
    );
    let raw = sqlx::query(
        "UPDATE grammar_lessons SET state = 'draft', checked_at = NULL WHERE version = 1",
    );
    assert!(
        raw.execute(&db.pool).await.is_err(),
        "the database refuses it too"
    );
}

#[tokio::test]
async fn f08_r02_a_duplicate_exercise_is_not_stored() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    topic(&db.pool, "GR-1-02", 2).await.unwrap();
    let content = plain("a");
    let stored = |kind, n, code| {
        let pool = db.pool.clone();
        let content = content.clone();
        async move { exercise(&pool, code, None, kind, n, &content).await }
    };
    assert_eq!(
        stored(ExerciseKind::FillBlank, 7, "GR-1-01").await,
        ExerciseInserted::Stored
    );
    assert_eq!(
        stored(ExerciseKind::FillBlank, 7, "GR-1-01").await,
        ExerciseInserted::Duplicate
    );
    assert_eq!(
        stored(ExerciseKind::VerbForm, 7, "GR-1-01").await,
        ExerciseInserted::Stored,
        "another kind"
    );
    assert_eq!(
        stored(ExerciseKind::FillBlank, 7, "GR-1-02").await,
        ExerciseInserted::Stored,
        "another topic"
    );
    let rows = db.count("SELECT count(*) FROM grammar_exercises").await;
    assert_eq!(rows, 3);
}

#[tokio::test]
async fn f08_r02_exercises_of_an_old_lesson_version_are_not_offered() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    lesson(&db.pool, "GR-1-01", 1).await;
    lesson(&db.pool, "GR-1-01", 2).await;
    let content = plain("a");
    exercise(
        &db.pool,
        "GR-1-01",
        Some(1),
        ExerciseKind::FillBlank,
        1,
        &content,
    )
    .await;
    exercise(
        &db.pool,
        "GR-1-01",
        Some(2),
        ExerciseKind::FillBlank,
        2,
        &content,
    )
    .await;
    exercise(
        &db.pool,
        "GR-1-01",
        None,
        ExerciseKind::FillBlank,
        3,
        &content,
    )
    .await;
    exercise(
        &db.pool,
        "GR-1-01",
        None,
        ExerciseKind::FillBlank,
        4,
        &content,
    )
    .await;
    exercise(
        &db.pool,
        "GR-1-01",
        None,
        ExerciseKind::FillBlank,
        5,
        &content,
    )
    .await;

    let mut conn = db.pool.acquire().await.unwrap();
    assert!(
        active_exercises(&mut conn, "GR-1-01", 50)
            .await
            .unwrap()
            .is_empty(),
        "no published lesson, nothing is offered"
    );
    drop(conn);
    publish(&db.pool, "GR-1-01", 1).await;
    publish(&db.pool, "GR-1-01", 2).await;
    let mut conn = db.pool.acquire().await.unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT exercise_id FROM grammar_exercises WHERE content_hash IN ($1, $2) ORDER BY content_hash",
    )
    .bind(hash(4))
    .bind(hash(5))
    .fetch_all(&db.pool)
    .await
    .unwrap();
    set_exercise_state(&mut conn, ids[0], ExerciseState::Held)
        .await
        .unwrap();
    set_exercise_state(&mut conn, ids[1], ExerciseState::Hidden)
        .await
        .unwrap();

    let offered = active_exercises_with_keys(&mut conn, "GR-1-01", 50)
        .await
        .unwrap();
    let mut versions: Vec<_> = offered.iter().map(|e| e.lesson_version).collect();
    versions.sort();
    assert_eq!(versions, [None, Some(2)]);
    assert_eq!(
        active_exercises(&mut conn, "GR-1-01", 1)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn f08_r01_the_session_view_has_no_answer_key() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    lesson(&db.pool, "GR-1-01", 1).await;
    publish(&db.pool, "GR-1-01", 1).await;
    let content = json!({
        "instruction": {"vi": "Choose vi", "en": "Choose"},
        "text": "She ___ home.",
        "options": ["go", "goes"],
        "accepted": ["goes"],
        "distractors": ["go"],
        "explanation": {"vi": "vì", "en": "because"}
    });
    exercise(
        &db.pool,
        "GR-1-01",
        None,
        ExerciseKind::ChooseAnswer,
        1,
        &content,
    )
    .await;
    let mut conn = db.pool.acquire().await.unwrap();
    let views = active_exercises(&mut conn, "GR-1-01", 10).await.unwrap();
    assert_eq!(views.len(), 1);
    let text = serde_json::to_string(&views[0]).unwrap();
    for key in ["accepted", "distractors", "explanation", "because"] {
        assert!(!text.contains(key), "{key} leaked: {text}");
    }
    assert!(text.contains("options"));
    let keyed = active_exercises_with_keys(&mut conn, "GR-1-01", 10)
        .await
        .unwrap();
    assert_eq!(keyed[0].content["accepted"], json!(["goes"]));
}

#[tokio::test]
async fn f08_r03_mastery_is_per_learner() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    topic(&db.pool, "GR-1-02", 2).await.unwrap();
    let (a, b, c) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let mut conn = db.pool.acquire().await.unwrap();
    let put = |level| PutMastery {
        topic_code: "GR-1-01",
        level,
        review_stage: 1,
        next_review_at: Some(NOW + Duration::days(1)),
    };
    let first = put_mastery(&mut conn, a, &put(Mastery::Learning), NOW)
        .await
        .unwrap();
    put_mastery(&mut conn, b, &put(Mastery::GoodAtExercises), NOW)
        .await
        .unwrap();
    let later = NOW + Duration::days(2);
    let again = put_mastery(&mut conn, a, &put(Mastery::Learning), later)
        .await
        .unwrap();
    assert_eq!(again.first_lesson_at, first.first_lesson_at);
    assert_eq!(again.level_changed_at, first.level_changed_at, "same level");
    let up = put_mastery(&mut conn, a, &put(Mastery::GoodAtExercises), later)
        .await
        .unwrap();
    assert_eq!(up.level_changed_at, later);
    assert_eq!(up.first_lesson_at, NOW);
    put_mastery(&mut conn, a, &put(Mastery::Learning), later)
        .await
        .unwrap();

    let map_a = topic_map(&mut conn, a).await.unwrap();
    let map_b = topic_map(&mut conn, b).await.unwrap();
    let map_c = topic_map(&mut conn, c).await.unwrap();
    assert_eq!(map_a[0].mastery, Some(Mastery::Learning));
    assert_eq!(map_b[0].mastery, Some(Mastery::GoodAtExercises));
    assert_eq!(map_c[0].mastery, None);
    assert_eq!(map_a[1].mastery, None);
    assert_eq!(map_a.len(), 2, "the join adds no rows");
    assert!(mastery(&mut conn, c, "GR-1-01").await.unwrap().is_none());
    assert_eq!(
        mastery(&mut conn, b, "GR-1-01")
            .await
            .unwrap()
            .unwrap()
            .level,
        Mastery::GoodAtExercises
    );
    let bad = PutMastery {
        review_stage: 6,
        ..put(Mastery::Learning)
    };
    assert!(matches!(
        put_mastery(&mut conn, a, &bad, NOW).await,
        Err(GrammarError::Rejected)
    ));
}

#[tokio::test]
async fn f08_r03_usable_cannot_be_written_yet() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    let user = Uuid::now_v7();
    let mut conn = db.pool.acquire().await.unwrap();
    let put = |level| PutMastery {
        topic_code: "GR-1-01",
        level,
        review_stage: 0,
        next_review_at: None,
    };
    put_mastery(&mut conn, user, &put(Mastery::Learning), NOW)
        .await
        .unwrap();
    let refused = put_mastery(&mut conn, user, &put(Mastery::Usable), NOW).await;
    assert!(matches!(refused, Err(GrammarError::UsableNotYet)));
    let kept = mastery(&mut conn, user, "GR-1-01").await.unwrap().unwrap();
    assert_eq!(kept.level, Mastery::Learning);
    let fresh = put_mastery(&mut conn, Uuid::now_v7(), &put(Mastery::Usable), NOW).await;
    assert!(matches!(fresh, Err(GrammarError::UsableNotYet)));
    assert_eq!(db.count("SELECT count(*) FROM grammar_mastery").await, 1);
}

#[tokio::test]
async fn f08_r11_review_results_keep_order_and_bounds() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    let user = Uuid::now_v7();
    let mut conn = db.pool.acquire().await.unwrap();
    let result = |answered, correct| NewResult {
        result_id: Uuid::now_v7(),
        topic_code: "GR-1-01",
        study_day: date!(2026 - 12 - 18),
        answered,
        correct,
    };
    assert!(matches!(
        record_review_result(&mut conn, user, &result(5, 6), NOW).await,
        Err(GrammarError::Rejected)
    ));
    assert!(matches!(
        record_review_result(&mut conn, user, &result(0, 0), NOW).await,
        Err(GrammarError::Rejected)
    ));
    for i in 0..25 {
        let at = NOW + Duration::minutes(i);
        record_review_result(&mut conn, user, &result(10, (i % 11) as i16), at)
            .await
            .unwrap();
    }
    let repeated = result(4, 4);
    record_review_result(&mut conn, user, &repeated, NOW + Duration::hours(1))
        .await
        .unwrap();
    record_review_result(&mut conn, user, &repeated, NOW + Duration::hours(2))
        .await
        .unwrap();

    let recent = recent_results(&mut conn, user, "GR-1-01", 3).await.unwrap();
    assert_eq!(recent.len(), 3);
    assert_eq!(recent[0].result_id, repeated.result_id);
    assert_eq!(recent[0].created_at, NOW + Duration::hours(1));
    assert!(recent[1].created_at > recent[2].created_at);
    assert_eq!(
        recent_results(&mut conn, user, "GR-1-01", 500)
            .await
            .unwrap()
            .len(),
        20
    );
    assert!(
        recent_results(&mut conn, Uuid::now_v7(), "GR-1-01", 5)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn f08_r03_mastery_and_results_are_removed_by_user_id() {
    let db = Db::new().await;
    topic(&db.pool, "GR-1-01", 1).await.unwrap();
    let (gone, kept) = (Uuid::now_v7(), Uuid::now_v7());
    let mut conn = db.pool.acquire().await.unwrap();
    for user in [gone, kept] {
        let put = PutMastery {
            topic_code: "GR-1-01",
            level: Mastery::Learning,
            review_stage: 0,
            next_review_at: None,
        };
        put_mastery(&mut conn, user, &put, NOW).await.unwrap();
        let result = NewResult {
            result_id: Uuid::now_v7(),
            topic_code: "GR-1-01",
            study_day: date!(2026 - 12 - 18),
            answered: 5,
            correct: 4,
        };
        record_review_result(&mut conn, user, &result, NOW)
            .await
            .unwrap();
    }
    for table in ["grammar_mastery", "grammar_review_results"] {
        let sql: &'static str = if table == "grammar_mastery" {
            "DELETE FROM grammar_mastery WHERE user_id = $1"
        } else {
            "DELETE FROM grammar_review_results WHERE user_id = $1"
        };
        sqlx::query(sql).bind(gone).execute(&db.pool).await.unwrap();
    }
    assert_eq!(db.count("SELECT count(*) FROM grammar_mastery").await, 1);
    assert_eq!(
        db.count("SELECT count(*) FROM grammar_review_results")
            .await,
        1
    );
    assert!(mastery(&mut conn, kept, "GR-1-01").await.unwrap().is_some());
    assert!(mastery(&mut conn, gone, "GR-1-01").await.unwrap().is_none());
}
