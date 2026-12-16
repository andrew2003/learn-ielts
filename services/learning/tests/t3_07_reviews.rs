//! The review log and the schedule computed from it (F07-R03, R09, F13-R01).

use learning::store::reviews::{self, Item, NewReview, NewUndo, Outcome, Rejection};
use learning::vocab::{Game, Memory, Rating};
use sqlx::Row;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::Db;
use crate::support::vocab::{blocked_or_done, card, now};

fn review(card_id: Uuid, rating: Rating, at: OffsetDateTime) -> NewReview {
    NewReview {
        op_id: Uuid::now_v7(),
        card_id,
        memory: Memory::Read,
        game: Game::Flashcard,
        rating,
        elapsed_ms: 1200,
        reviewed_at: at,
    }
}

fn undo(target: Uuid, at: OffsetDateTime) -> Item {
    Item::Undo(NewUndo {
        op_id: Uuid::now_v7(),
        undo_op_id: target,
        reviewed_at: at,
    })
}

async fn record(db: &Db, user_id: Uuid, items: &[Item]) -> Outcome {
    let mut tx = db.pool.begin().await.unwrap();
    let outcome = reviews::record(&mut tx, user_id, items, now())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    outcome
}

/// Everything the schedule keeps for one memory of a card.
#[derive(Debug, Clone, PartialEq)]
struct Stored {
    stability: Option<f32>,
    difficulty: Option<f32>,
    due_at: Option<OffsetDateTime>,
    scheduled_due_at: Option<OffsetDateTime>,
    reps: i32,
    lapses: i32,
    params_version: Option<i32>,
}

async fn stored(db: &Db, card_id: Uuid) -> Stored {
    let row = sqlx::query(
        "SELECT stability, difficulty, due_at, scheduled_due_at, reps, lapses, params_version \
         FROM card_memories WHERE card_id = $1 AND memory = 'read'",
    )
    .bind(card_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    Stored {
        stability: row.get("stability"),
        difficulty: row.get("difficulty"),
        due_at: row.get("due_at"),
        scheduled_due_at: row.get("scheduled_due_at"),
        reps: row.get("reps"),
        lapses: row.get("lapses"),
        params_version: row.get("params_version"),
    }
}

/// Days before now, far enough from midnight to stay in the past.
fn days_ago(days: i64) -> OffsetDateTime {
    now() - Duration::days(days)
}

#[tokio::test]
async fn f07_r03_a_review_schedules_the_card_and_reports_the_new_date() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let id = card(&db.pool, user, "derive").await;
    let item = review(id, Rating::Good, now());

    let outcome = record(&db, user, &[Item::Review(item.clone())]).await;

    assert_eq!(outcome.applied, [item.op_id]);
    assert!(outcome.duplicates.is_empty() && outcome.rejected.is_empty());
    let after = stored(&db, id).await;
    assert_eq!(
        (after.reps, after.lapses, after.params_version),
        (1, 0, Some(1))
    );
    assert!(after.due_at.unwrap() > item.reviewed_at);
    assert_eq!(outcome.states.len(), 1);
    assert_eq!(outcome.states[0].card_id, id);
    assert_eq!(outcome.states[0].memory, Memory::Read);
    assert_eq!(outcome.states[0].due_at, after.due_at);
}

#[tokio::test]
async fn f07_r03_replay_is_the_same_in_any_arrival_order() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let ordered = card(&db.pool, user, "permit").await;
    let shuffled = card(&db.pool, user, "herb").await;
    let start = now();
    let plan = [
        (Rating::Good, 40),
        (Rating::Hard, 30),
        (Rating::Again, 20),
        (Rating::Easy, 5),
    ];
    let item = |card_id: Uuid, index: usize| {
        let (rating, days) = plan[index];
        Item::Review(review(card_id, rating, start - Duration::days(days)))
    };
    for index in 0..plan.len() {
        record(&db, user, &[item(ordered, index)]).await;
    }
    // The same reviews: a mixed batch first, then one that arrives late.
    record(
        &db,
        user,
        &[item(shuffled, 3), item(shuffled, 0), item(shuffled, 2)],
    )
    .await;
    record(&db, user, &[item(shuffled, 1)]).await;

    let (a, b) = (stored(&db, ordered).await, stored(&db, shuffled).await);
    assert_eq!((a.reps, a.lapses), (4, 1));
    assert_eq!(a, b);
}

#[tokio::test]
async fn f07_r09_multiple_choice_never_schedules_easy() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let at = now();
    let mut states = Vec::new();
    for (word, game, rating) in [
        ("one", Game::Flashcard, Rating::Good),
        ("two", Game::CatchSound, Rating::Easy),
        ("three", Game::SynonymPairs, Rating::Easy),
        ("four", Game::CollocationMatch, Rating::Easy),
        ("five", Game::Flashcard, Rating::Easy),
        ("six", Game::TypeByEar, Rating::Easy),
    ] {
        let id = card(&db.pool, user, word).await;
        let item = NewReview {
            game,
            ..review(id, rating, at)
        };
        record(&db, user, &[Item::Review(item)]).await;
        states.push(stored(&db, id).await);
    }
    let [good, sound, pairs, matched, flashcard, typed]: [Stored; 6] = states.try_into().unwrap();
    for choice in [sound, pairs, matched] {
        assert_eq!(choice, good);
    }
    assert!(flashcard.scheduled_due_at > good.scheduled_due_at);
    assert_eq!(typed, flashcard);
    // The log keeps what was sent.
    assert_eq!(
        db.count("SELECT count(*) FROM reviews WHERE rating = 'easy'")
            .await,
        5
    );
}

#[tokio::test]
async fn f07_r03_undo_removes_a_review_from_the_schedule() {
    let db = Db::new().await;
    let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
    let id = card(&db.pool, anna, "indicate").await;
    let first = review(id, Rating::Good, days_ago(10));
    record(&db, anna, &[Item::Review(first.clone())]).await;
    let before = stored(&db, id).await;
    let second = review(id, Rating::Again, days_ago(1));
    record(&db, anna, &[Item::Review(second.clone())]).await;
    assert_ne!(stored(&db, id).await, before);

    let outcome = record(&db, anna, &[undo(second.op_id, now())]).await;
    assert_eq!(outcome.applied.len(), 1);
    assert_eq!(stored(&db, id).await, before);
    assert_eq!(outcome.states[0].due_at, before.due_at);

    // Nothing left: the memory is new again.
    let outcome = record(&db, anna, &[undo(first.op_id, now())]).await;
    assert_eq!(outcome.states[0].due_at, None);
    let empty = stored(&db, id).await;
    assert_eq!((empty.reps, empty.due_at, empty.stability), (0, None, None));

    // An op that does not exist, another learner's op, and an undo of an undo.
    let bens = card(&db.pool, ben, "indicate").await;
    let theirs = review(bens, Rating::Good, now());
    record(&db, ben, &[Item::Review(theirs.clone())]).await;
    let an_undo: Uuid = sqlx::query_scalar(
        "SELECT op_id FROM reviews WHERE user_id = $1 AND undo_op_id IS NOT NULL LIMIT 1",
    )
    .bind(anna)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    for target in [Uuid::now_v7(), theirs.op_id, an_undo] {
        let item = undo(target, now());
        let outcome = record(&db, anna, std::slice::from_ref(&item)).await;
        assert_eq!(outcome.rejected, [(item.op_id(), Rejection::UnknownOp)]);
        assert!(outcome.applied.is_empty() && outcome.states.is_empty());
    }
    assert_eq!(stored(&db, bens).await.reps, 1);
}

#[tokio::test]
async fn f07_r03_a_review_and_its_undo_may_arrive_together() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let id = card(&db.pool, user, "object").await;
    let item = review(id, Rating::Good, now());
    // The undo comes first in the batch.
    let outcome = record(
        &db,
        user,
        &[undo(item.op_id, now()), Item::Review(item.clone())],
    )
    .await;
    assert_eq!(outcome.applied.len(), 2);
    assert_eq!(stored(&db, id).await.reps, 0);
}

/// The op ids of the log of one card, by time of review, with `true` for an undo.
async fn log_of(db: &Db, card_id: Uuid) -> Vec<(Uuid, bool)> {
    sqlx::query_as(
        "SELECT op_id, undo_op_id IS NOT NULL FROM reviews WHERE card_id = $1 \
         ORDER BY reviewed_at, op_id",
    )
    .bind(card_id)
    .fetch_all(&db.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn f13_r01_the_first_item_of_an_op_wins_whatever_its_kind() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let id = card(&db.pool, user, "venue").await;
    let kept = review(id, Rating::Good, days_ago(3));
    record(&db, user, &[Item::Review(kept.clone())]).await;

    // Undo first: the undo is stored and the review with the same op is the duplicate.
    let shared = Uuid::now_v7();
    let late = NewReview {
        op_id: shared,
        ..review(id, Rating::Again, days_ago(1))
    };
    let first_undo = Item::Undo(NewUndo {
        op_id: shared,
        undo_op_id: kept.op_id,
        reviewed_at: now(),
    });
    let outcome = record(&db, user, &[first_undo, Item::Review(late.clone())]).await;
    assert_eq!(outcome.applied, [shared]);
    assert_eq!(outcome.duplicates, [shared]);
    assert!(outcome.rejected.is_empty());
    assert_eq!(log_of(&db, id).await, [(kept.op_id, false), (shared, true)]);
    let empty = stored(&db, id).await;
    assert_eq!((empty.reps, empty.due_at), (0, None));
    assert!(outcome.states.iter().all(|state| state.due_at.is_none()));

    // Review first: the review is stored and the undo with the same op is the duplicate.
    let other = card(&db.pool, user, "verdict").await;
    let base = review(other, Rating::Good, days_ago(3));
    record(&db, user, &[Item::Review(base.clone())]).await;
    let op = Uuid::now_v7();
    let first_review = NewReview {
        op_id: op,
        ..review(other, Rating::Good, days_ago(1))
    };
    let second_undo = Item::Undo(NewUndo {
        op_id: op,
        undo_op_id: base.op_id,
        reviewed_at: now(),
    });
    let outcome = record(&db, user, &[Item::Review(first_review), second_undo]).await;
    assert_eq!(outcome.applied, [op]);
    assert_eq!(outcome.duplicates, [op]);
    assert_eq!(log_of(&db, other).await, [(base.op_id, false), (op, false)]);
    assert_eq!(stored(&db, other).await.reps, 2);
}

#[tokio::test]
async fn f13_r01_a_refused_undo_does_not_hide_the_review_after_it() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let id = card(&db.pool, user, "lecture").await;
    for refused in [
        NewUndo {
            op_id: Uuid::now_v7(),
            undo_op_id: Uuid::now_v7(),
            reviewed_at: now(),
        },
        NewUndo {
            op_id: Uuid::now_v7(),
            undo_op_id: Uuid::now_v7(),
            reviewed_at: now() + Duration::hours(1),
        },
    ] {
        let item = NewReview {
            op_id: refused.op_id,
            ..review(id, Rating::Good, now())
        };
        let outcome = record(
            &db,
            user,
            &[Item::Undo(refused.clone()), Item::Review(item)],
        )
        .await;
        assert_eq!(outcome.applied, [refused.op_id]);
        assert!(outcome.duplicates.is_empty());
        assert_eq!(outcome.rejected.len(), 1);
    }
    let log = log_of(&db, id).await;
    assert_eq!(log.len(), 2);
    assert!(log.iter().all(|(_, is_undo)| !is_undo));
    // An undo that cancels itself is an undo of an undo.
    let op = Uuid::now_v7();
    let itself = Item::Undo(NewUndo {
        op_id: op,
        undo_op_id: op,
        reviewed_at: now(),
    });
    let item = NewReview {
        op_id: op,
        ..review(id, Rating::Good, now())
    };
    let outcome = record(&db, user, &[itself, Item::Review(item)]).await;
    assert_eq!(outcome.rejected, [(op, Rejection::UnknownOp)]);
    assert_eq!(outcome.applied, [op]);
    assert_eq!(log_of(&db, id).await.len(), 3);
}

#[tokio::test]
async fn f07_r03_review_log_refuses_update() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let id = card(&db.pool, user, "clothes").await;
    record(&db, user, &[Item::Review(review(id, Rating::Good, now()))]).await;

    let refused = sqlx::query("UPDATE reviews SET rating = 'again'")
        .execute(&db.pool)
        .await;

    assert!(refused.is_err());
    assert_eq!(
        db.count("SELECT count(*) FROM reviews WHERE rating = 'good'")
            .await,
        1
    );
}

#[tokio::test]
async fn f13_r01_the_same_op_counts_once() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let id = card(&db.pool, user, "nutrition").await;
    let item = review(id, Rating::Good, days_ago(3));
    let batch = [Item::Review(item.clone())];
    record(&db, user, &batch).await;

    let again = record(&db, user, &batch).await;
    assert_eq!(again.duplicates, [item.op_id]);
    assert!(again.applied.is_empty() && again.rejected.is_empty());
    assert_eq!(stored(&db, id).await.reps, 1);
    // A lost answer is asked for again: the state is in it.
    assert_eq!(again.states.len(), 1);
    assert_eq!(again.states[0].due_at, stored(&db, id).await.due_at);

    // Twice in one batch: the first wins, even when the second says something else.
    let twice = review(id, Rating::Good, days_ago(1));
    let other = NewReview {
        rating: Rating::Again,
        reviewed_at: days_ago(0),
        ..twice.clone()
    };
    let outcome = record(
        &db,
        user,
        &[Item::Review(twice.clone()), Item::Review(other)],
    )
    .await;
    assert_eq!(outcome.applied, [twice.op_id]);
    assert_eq!(outcome.duplicates, [twice.op_id]);
    let state = stored(&db, id).await;
    assert_eq!((state.reps, state.lapses), (2, 0));

    // The same op id of another learner is unrelated.
    let ben = Uuid::now_v7();
    let bens = card(&db.pool, ben, "nutrition").await;
    let theirs = NewReview {
        card_id: bens,
        ..item.clone()
    };
    let outcome = record(&db, ben, &[Item::Review(theirs)]).await;
    assert_eq!(outcome.applied, [item.op_id]);
}

#[tokio::test]
async fn f13_r01_two_devices_at_once_lose_nothing() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let id = card(&db.pool, user, "schedule").await;
    let reference = card(&db.pool, user, "window").await;
    let phone = review(id, Rating::Good, days_ago(9));
    let laptop = review(id, Rating::Good, days_ago(2));
    for item in [&phone, &laptop] {
        let copy = NewReview {
            op_id: Uuid::now_v7(),
            card_id: reference,
            ..item.clone()
        };
        record(&db, user, &[Item::Review(copy)]).await;
    }

    let mut tx = db.pool.begin().await.unwrap();
    reviews::record(&mut tx, user, &[Item::Review(phone)], now())
        .await
        .unwrap();
    let pool = db.pool.clone();
    let second = tokio::spawn(async move {
        let mut tx = pool.begin().await.unwrap();
        reviews::record(&mut tx, user, &[Item::Review(laptop)], now())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    });
    blocked_or_done(&db.pool, &second).await;
    tx.commit().await.unwrap();
    second.await.unwrap();

    let state = stored(&db, id).await;
    assert_eq!(state.reps, 2);
    assert_eq!(state, stored(&db, reference).await);
}

#[tokio::test]
async fn f07_r03_bad_items_do_not_fail_the_batch() {
    let db = Db::new().await;
    let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
    let annas = card(&db.pool, anna, "morning").await;
    let bens = card(&db.pool, ben, "morning").await;
    let future = review(annas, Rating::Good, now() + Duration::minutes(3));
    let stolen = review(bens, Rating::Good, now());
    let good = review(annas, Rating::Good, now() + Duration::seconds(60));

    let outcome = record(
        &db,
        anna,
        &[
            Item::Review(future.clone()),
            Item::Review(stolen.clone()),
            Item::Review(good.clone()),
        ],
    )
    .await;

    assert_eq!(outcome.applied, [good.op_id]);
    assert_eq!(
        outcome.rejected,
        [
            (future.op_id, Rejection::FutureTime),
            (stolen.op_id, Rejection::UnknownCard),
        ]
    );
    assert_eq!(stored(&db, bens).await.reps, 0);
    assert_eq!(db.count("SELECT count(*) FROM reviews").await, 1);
}

#[tokio::test]
async fn f07_r03_a_deleted_card_still_takes_its_late_reviews() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let id = card(&db.pool, user, "comprehensive").await;
    sqlx::query("UPDATE cards SET deleted_at = now()")
        .execute(&db.pool)
        .await
        .unwrap();
    let outcome = record(&db, user, &[Item::Review(review(id, Rating::Good, now()))]).await;
    assert_eq!(outcome.applied.len(), 1);
}
