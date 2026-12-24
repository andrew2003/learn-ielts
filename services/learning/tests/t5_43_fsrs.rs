//! Schedule parameters fitted to one learner (F07-R03).

use std::sync::atomic::{AtomicUsize, Ordering};

use common::db::{Service, ServiceCredential};
use learning::fsrs_fit::{self, Trainer};
use learning::store::reviews::{self, Item, NewReview};
use learning::vocab::schedule::{LogEntry, Parameters, Retention, replay, replay_using};
use learning::vocab::{Game, Memory, Rating};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::Api;
use crate::support::vocab::card;

const EXE: &str = env!("CARGO_BIN_EXE_learning");
const DAYS: [i32; 8] = [0, 1, 3, 7, 15, 31, 63, 127];

fn now_of(api: &Api) -> OffsetDateTime {
    let now = api.now();
    now.replace_nanosecond(now.nanosecond() / 1000 * 1000)
        .unwrap()
}

/// `count` reviews of a learner who remembers far better than the defaults expect: each card is
/// seen on `DAYS` and almost always known, the last time more than two months ago.
async fn seed(api: &Api, user: Uuid, count: i32) {
    let cards = (count + 7) / 8;
    let start = now_of(api) - Duration::days(200);
    sqlx::query(
        "WITH made AS (\
             INSERT INTO cards (id, user_id, headword, headword_key, meaning_key, created_at, \
             updated_at) \
             SELECT gen_random_uuid(), $1, $5 || n, $5 || n, 'text:' || n, $2, $2 \
             FROM generate_series(1, $3::int) AS n RETURNING id, headword), \
         memories AS (\
             INSERT INTO card_memories (card_id, memory, user_id, enabled) \
             SELECT id, 'read', $1, true FROM made RETURNING card_id), \
         planned AS (\
             SELECT m.id, d.days, row_number() OVER (ORDER BY m.headword, d.days) AS place \
             FROM made m CROSS JOIN unnest($6::int[]) AS d(days)) \
         INSERT INTO reviews (user_id, op_id, card_id, memory, game, rating, elapsed_ms, \
         reviewed_at, local_date, received_at) \
         SELECT $1, gen_random_uuid(), id, 'read', 'flashcard', \
         CASE WHEN place % 23 = 0 THEN 'again' ELSE 'good' END, 900, \
         $2::timestamptz + make_interval(days => days, mins => place::int % 300), \
         (($2::timestamptz + make_interval(days => days, mins => place::int % 300)) \
              AT TIME ZONE 'UTC' + interval '7 hours')::date, $2 \
         FROM planned WHERE place <= $4",
    )
    .bind(user)
    .bind(start)
    .bind(cards)
    .bind(i64::from(count))
    .bind(format!("w{}-", Uuid::now_v7().simple()))
    .bind(DAYS.to_vec())
    .execute(&api.db.pool)
    .await
    .unwrap();
}

async fn versions(api: &Api, user: Uuid) -> Vec<(i32, i32, bool)> {
    sqlx::query_as(
        "SELECT version, reviews_used, retired_at IS NOT NULL FROM fsrs_params \
         WHERE user_id = $1 ORDER BY version",
    )
    .bind(user)
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

async fn stored(api: &Api, user: Uuid, version: i32) -> Parameters {
    let values: Vec<f32> = sqlx::query_scalar(
        "SELECT parameters FROM fsrs_params WHERE user_id = $1 AND version = $2",
    )
    .bind(user)
    .bind(version)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    Parameters { version, values }
}

async fn log_of(api: &Api, user: Uuid, card_id: Uuid) -> Vec<LogEntry> {
    let mut conn = api.db.pool.acquire().await.unwrap();
    reviews::logs_of(&mut conn, user, &[card_id])
        .await
        .unwrap()
        .remove(&(card_id, Memory::Read))
        .unwrap()
}

async fn review(api: &Api, user: Uuid, card_id: Uuid, at: OffsetDateTime) -> OffsetDateTime {
    let mut tx = api.db.pool.begin().await.unwrap();
    let item = Item::Review(NewReview {
        op_id: Uuid::now_v7(),
        card_id,
        memory: Memory::Read,
        game: Game::Flashcard,
        rating: Rating::Good,
        elapsed_ms: 800,
        reviewed_at: at,
    });
    let outcome = reviews::record(&mut tx, user, &[item], at).await.unwrap();
    tx.commit().await.unwrap();
    outcome.states[0].due_at.unwrap()
}

async fn params_version(api: &Api, card_id: Uuid) -> Option<i32> {
    sqlx::query_scalar(
        "SELECT params_version FROM card_memories WHERE card_id = $1 AND memory = 'read'",
    )
    .bind(card_id)
    .fetch_one(&api.db.pool)
    .await
    .unwrap()
}

/// A trainer whose answer is far from any memory: cards are forgotten at once.
const POOR: Trainer = |_| {
    let mut values = fsrs::FSRS6_DEFAULT_PARAMETERS.to_vec();
    values[..4].fill(0.01);
    Some(values)
};
const NOT_FINITE: Trainer = |_| {
    let mut values = fsrs::FSRS6_DEFAULT_PARAMETERS.to_vec();
    values[0] = f32::NAN;
    Some(values)
};
const TOO_SHORT: Trainer = |_| Some(vec![1.0; 5]);
const FAILS: Trainer = |_| None;

#[tokio::test]
async fn f07_r03_under_1000_reviews_defaults() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    seed(&api, user, 999).await;
    assert_eq!(fsrs_fit::run_once(&api.state, fsrs_fit::train).await, 0);
    assert_eq!(versions(&api, user).await, []);

    // A review taken back does not count towards the thousand.
    seed(&api, user, 2).await;
    sqlx::query(
        "INSERT INTO reviews (user_id, op_id, card_id, memory, undo_op_id, reviewed_at, \
         local_date, received_at) \
         SELECT user_id, gen_random_uuid(), card_id, memory, op_id, reviewed_at, local_date, \
         received_at FROM reviews WHERE user_id = $1 ORDER BY op_id LIMIT 2",
    )
    .bind(user)
    .execute(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(fsrs_fit::run_once(&api.state, fsrs_fit::train).await, 0);
    assert_eq!(versions(&api, user).await, []);
}

#[tokio::test]
async fn f07_r03_a_fit_is_used_and_rolls_back() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    seed(&api, user, 1000).await;
    let fresh = card(&api.db.pool, user, "curator").await;
    let first = review(&api, user, fresh, now_of(&api) - Duration::days(20)).await;
    assert_eq!(params_version(&api, fresh).await, Some(1));
    let due: Vec<Option<OffsetDateTime>> =
        sqlx::query_scalar("SELECT due_at FROM card_memories ORDER BY card_id, memory")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();

    assert_eq!(fsrs_fit::run_once(&api.state, fsrs_fit::train).await, 1);
    assert_eq!(versions(&api, user).await, [(2, 1001, false)]);
    let fitted = stored(&api, user, 2).await;
    assert_ne!(fitted.values, Parameters::default().values);
    // No card is moved before its next review.
    let after: Vec<Option<OffsetDateTime>> =
        sqlx::query_scalar("SELECT due_at FROM card_memories ORDER BY card_id, memory")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(after, due);

    let at = now_of(&api);
    let second = review(&api, user, fresh, at).await;
    let log = log_of(&api, user, fresh).await;
    let with_fit = replay_using(&log, Retention::Usual, &fitted)
        .unwrap()
        .unwrap();
    assert_eq!(second, with_fit.due_at);
    assert_ne!(second, replay(&log).unwrap().unwrap().due_at);
    assert_eq!(params_version(&api, fresh).await, Some(2));
    assert!(first < second);

    // The command takes the newest parameters away; the next review uses the ones before.
    let url = api.db.db.url_for(
        Service::Learning.account(),
        &ServiceCredential::development(Service::Learning).password,
    );
    let output = std::process::Command::new(EXE)
        .args(["fsrs-rollback", "--user", &user.to_string()])
        .env_remove("DATABASE_ADMIN_URL")
        .env("DATABASE_URL", url)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "retired version 2; version 1 is used from the next review"
    );
    assert_eq!(versions(&api, user).await, [(2, 1001, true)]);
    let third = review(&api, user, fresh, at + Duration::days(1)).await;
    let log = log_of(&api, user, fresh).await;
    assert_eq!(third, replay(&log).unwrap().unwrap().due_at);
    assert_eq!(params_version(&api, fresh).await, Some(1));

    // Rolled back parameters are not fitted again the next night.
    assert_eq!(fsrs_fit::run_once(&api.state, fsrs_fit::train).await, 0);
}

#[tokio::test]
async fn f07_r03_a_fit_that_is_not_better_is_stored_nowhere() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    seed(&api, user, 1000).await;
    for trainer in [POOR, NOT_FINITE, TOO_SHORT, FAILS] {
        assert_eq!(fsrs_fit::run_once(&api.state, trainer).await, 0);
        assert_eq!(versions(&api, user).await, []);
    }
}

#[tokio::test]
async fn f07_r03_the_next_fit_waits_for_a_week_and_500_new_reviews() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let counting: Trainer = |_| {
        CALLS.fetch_add(1, Ordering::SeqCst);
        None
    };
    let api = Api::new().await;
    let user = Uuid::now_v7();
    seed(&api, user, 1000).await;
    assert_eq!(fsrs_fit::run_once(&api.state, fsrs_fit::train).await, 1);

    seed(&api, user, 499).await;
    api.clock.advance(8 * 86_400);
    fsrs_fit::run_once(&api.state, counting).await;
    assert_eq!(CALLS.load(Ordering::SeqCst), 0, "499 new reviews");
    seed(&api, user, 1).await;
    api.clock.advance(-2 * 86_400);
    fsrs_fit::run_once(&api.state, counting).await;
    assert_eq!(CALLS.load(Ordering::SeqCst), 0, "six days after the fit");
    api.clock.advance(86_400);
    fsrs_fit::run_once(&api.state, counting).await;
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn f07_r03_at_most_50_learners_a_night() {
    let api = Api::new().await;
    for _ in 0..51 {
        seed(&api, Uuid::now_v7(), 1000).await;
    }
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let counting: Trainer = |_| {
        CALLS.fetch_add(1, Ordering::SeqCst);
        None
    };
    fsrs_fit::run_once(&api.state, counting).await;
    assert_eq!(CALLS.load(Ordering::SeqCst), 50);
}
