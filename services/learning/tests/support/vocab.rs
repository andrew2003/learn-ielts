// Each test file uses a different part of these helpers.
#![allow(dead_code)]

use learning::store::cards::{self, Inserted, NewCard};
use learning::vocab::card::Origin;
use sqlx::PgPool;
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

/// The database keeps microseconds: times are compared after the same cut.
pub fn now() -> OffsetDateTime {
    let now = OffsetDateTime::now_utc().to_offset(UtcOffset::UTC);
    now.replace_nanosecond(now.nanosecond() / 1000 * 1000)
        .unwrap()
}

pub fn new_card(user_id: Uuid, headword: &str) -> NewCard {
    NewCard {
        id: Uuid::now_v7(),
        user_id,
        headword: headword.to_owned(),
        sense_id: None,
        pos: Some("noun".to_owned()),
        ipa_uk: None,
        ipa_us: None,
        meaning_vi: None,
        meaning_en: Some(format!("the meaning of {}", headword.trim().to_lowercase())),
        word_family: Vec::new(),
        topic: None,
        cefr: None,
        note: None,
        needs_check: false,
        use_memory: false,
        origin: Origin::Manual,
    }
}

pub async fn insert(pool: &PgPool, card: &NewCard) -> Inserted {
    let mut tx = pool.begin().await.unwrap();
    let inserted = cards::insert_card(&mut tx, card, now()).await.unwrap();
    tx.commit().await.unwrap();
    inserted
}

/// A stored card of `user_id`; its id.
pub async fn card(pool: &PgPool, user_id: Uuid, headword: &str) -> Uuid {
    match insert(pool, &new_card(user_id, headword)).await {
        Inserted::Created(id) => id,
        Inserted::Exists(_) => panic!("the card was already there"),
    }
}

/// Returns once `task` has finished or a session of this database waits for a lock, so the
/// other transaction can be committed at a known point.
pub async fn blocked_or_done<T>(pool: &PgPool, task: &tokio::task::JoinHandle<T>) {
    for _ in 0..100_000 {
        if task.is_finished() {
            return;
        }
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting > 0 {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the second call neither finished nor waited");
}
