//! How long a long list and a large collection take. Run by hand:
//! `cargo test -p learning --test integration t3_05_measure -- --ignored --nocapture`.

use std::time::Instant;

use serde_json::json;
use uuid::Uuid;

use crate::support::cards::{CARDS, api, post};

#[tokio::test]
#[ignore = "measures time; run by hand"]
async fn t3_05_measure_import_and_queue() {
    let api = api().await;
    let user = Uuid::now_v7();

    let text: String = (0..1000)
        .map(|number| format!("word {number} - meaning {number}\n"))
        .collect();
    let imports = format!("{CARDS}/imports");
    let started = Instant::now();
    let preview = post(
        &api,
        user,
        &imports,
        &json!({"kind": "paste", "text": text}),
    )
    .await;
    let previewed = started.elapsed();
    assert_eq!(preview.status, 201, "{}", preview.text());
    let id = preview.json()["import_id"].as_str().unwrap().to_owned();
    let started = Instant::now();
    let commit = post(&api, user, &format!("{imports}/{id}/commit"), &json!({})).await;
    let committed = started.elapsed();
    assert_eq!(commit.json()["created"], 1000, "{}", commit.text());
    println!("1,000 rows: preview {previewed:?}, commit {committed:?}");

    // 4,000 more cards, then 3,000 of all 5,000 reviewed a month ago and due.
    sqlx::query(
        "WITH made AS (\
             INSERT INTO cards (id, user_id, headword, headword_key, meaning_key, meaning_en, \
             paraphrases, collocations, created_at, updated_at) \
             SELECT gen_random_uuid(), $1, 'more' || n, 'more' || n, 'text:' || n, 'meaning', \
             '[\"like\"]', jsonb_build_array('make more' || n), $2, $2 \
             FROM generate_series(1, 4000) AS n RETURNING id, user_id) \
         INSERT INTO card_memories (card_id, memory, user_id, enabled) \
         SELECT id, memory, user_id, memory <> 'use' FROM made \
         CROSS JOIN (VALUES ('read'), ('listen'), ('use')) AS m(memory)",
    )
    .bind(user)
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query(
        "WITH picked AS (SELECT id FROM cards WHERE user_id = $1 ORDER BY id LIMIT 3000), \
         done AS (\
             INSERT INTO reviews (user_id, op_id, card_id, memory, game, rating, elapsed_ms, \
             reviewed_at, local_date, received_at) \
             SELECT $1, gen_random_uuid(), p.id, m.memory, 'flashcard', 'good', 1000, \
             $2::timestamptz - interval '30 days', ($2::timestamptz - interval '30 days')::date, \
             $2 FROM picked p CROSS JOIN (VALUES ('read'), ('listen')) AS m(memory) \
             RETURNING card_id, memory) \
         UPDATE card_memories c SET reps = 1, stability = 2, difficulty = 5, \
         stability_fast = 2, due_at = $2::timestamptz - interval '28 days', \
         scheduled_due_at = $2::timestamptz - interval '28 days', \
         last_scheduled_day = ($2::timestamptz - interval '30 days')::date, params_version = 1 \
         FROM done WHERE c.card_id = done.card_id AND c.memory = done.memory",
    )
    .bind(user)
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query("ANALYZE").execute(&api.db.pool).await.unwrap();
    assert_eq!(api.db.count("SELECT count(*) FROM cards").await, 5000);

    for query in ["", "?games=true"] {
        let mut times = Vec::new();
        for _ in 0..5 {
            let started = Instant::now();
            let reply = api
                .get_as(user, &format!("/api/v1/reviews/queue{query}"))
                .await;
            times.push(started.elapsed());
            assert_eq!(reply.status, 200, "{}", reply.text());
            assert_eq!(reply.json()["items"].as_array().unwrap().len(), 20);
        }
        times.sort_unstable();
        println!("queue{query} with 5,000 cards: median {:?}", times[2]);
    }
    let started = Instant::now();
    let round = post(&api, user, "/api/v1/games/synonym_pairs/rounds", &json!({})).await;
    println!("round with 5,000 cards: {:?}", started.elapsed());
    assert_eq!(round.status, 200, "{}", round.text());
}
