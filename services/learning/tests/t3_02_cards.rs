//! Cards: one per meaning of a word per learner, with their three memories (F07-R01, R06).

use learning::store::cards::{self, Inserted};
use sqlx::Row;
use uuid::Uuid;

use crate::support::Db;
use crate::support::vocab::{blocked_or_done, card, insert, new_card, now};

#[tokio::test]
async fn f07_r01_one_card_per_meaning() {
    let db = Db::new().await;
    let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
    let first = new_card(anna, "record");
    assert_eq!(insert(&db.pool, &first).await, Inserted::Created(first.id));

    // The same word and meaning, however it is typed, is the card that is there.
    let same = new_card(anna, "  RECORD ");
    assert_eq!(insert(&db.pool, &same).await, Inserted::Exists(first.id));

    // Another meaning of the word is another card.
    let mut verb = new_card(anna, "record");
    verb.pos = Some("verb".to_owned());
    assert_eq!(insert(&db.pool, &verb).await, Inserted::Created(verb.id));
    let mut picked = new_card(anna, "record");
    picked.sense_id = Some(Uuid::from_u128(1));
    assert_eq!(
        insert(&db.pool, &picked).await,
        Inserted::Created(picked.id)
    );

    // Another learner has their own card.
    let other = new_card(ben, "record");
    assert_eq!(insert(&db.pool, &other).await, Inserted::Created(other.id));

    // A deleted card does not block a new one.
    sqlx::query("UPDATE cards SET deleted_at = now() WHERE id = $1")
        .bind(first.id)
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(insert(&db.pool, &same).await, Inserted::Created(same.id));
}

#[tokio::test]
async fn f07_r01_two_calls_at_once_make_one_card() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let first = new_card(user, "habitat");
    let second = new_card(user, "habitat");

    let mut tx = db.pool.begin().await.unwrap();
    let created = cards::insert_card(&mut tx, &first, now()).await.unwrap();
    assert_eq!(created, Inserted::Created(first.id));

    let pool = db.pool.clone();
    let racing = tokio::spawn(async move { insert(&pool, &second).await });
    blocked_or_done(&db.pool, &racing).await;
    tx.commit().await.unwrap();

    assert_eq!(racing.await.unwrap(), Inserted::Exists(first.id));
    assert_eq!(db.count("SELECT count(*) FROM cards").await, 1);
    assert_eq!(db.count("SELECT count(*) FROM card_memories").await, 3);
}

async fn memories(db: &Db, card_id: Uuid) -> Vec<(String, bool, bool)> {
    sqlx::query(
        "SELECT memory, enabled, \
         (due_at IS NULL AND stability IS NULL AND reps = 0 AND lapses = 0) AS unscheduled \
         FROM card_memories WHERE card_id = $1 ORDER BY memory",
    )
    .bind(card_id)
    .fetch_all(&db.pool)
    .await
    .unwrap()
    .into_iter()
    .map(|row| {
        (
            row.get("memory"),
            row.get("enabled"),
            row.get("unscheduled"),
        )
    })
    .collect()
}

#[tokio::test]
async fn f07_r06_new_card_has_three_memories() {
    let db = Db::new().await;
    let user = Uuid::now_v7();
    let plain = card(&db.pool, user, "literacy").await;
    let listed = |use_on: bool| {
        vec![
            ("listen".to_owned(), true, true),
            ("read".to_owned(), true, true),
            ("use".to_owned(), use_on, true),
        ]
    };
    assert_eq!(memories(&db, plain).await, listed(false));

    let mut with_use = new_card(user, "workforce");
    with_use.use_memory = true;
    insert(&db.pool, &with_use).await;
    assert_eq!(memories(&db, with_use.id).await, listed(true));
}

#[tokio::test]
async fn f07_r01_a_row_cannot_point_at_another_learners_card() {
    let db = Db::new().await;
    let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
    let annas = card(&db.pool, anna, "market").await;
    let insert_context = |owner: Uuid| {
        sqlx::query(
            "INSERT INTO card_contexts (id, user_id, card_id, sentence, sentence_hash, \
             source_kind, created_at) \
             VALUES ($1, $2, $3, 'A sentence.', sha256('x'), 'manual', now())",
        )
        .bind(Uuid::now_v7())
        .bind(owner)
        .bind(annas)
        .execute(&db.pool)
    };
    assert!(insert_context(ben).await.is_err());
    assert!(insert_context(anna).await.is_ok());
}
