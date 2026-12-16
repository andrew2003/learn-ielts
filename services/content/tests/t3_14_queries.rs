#![cfg(test)]

//! The only test of this file: it counts the statements of one call, and another test running
//! beside it could switch the counting off.

mod support;

use content::domain::tree::{Sentence, Transcript, TranscriptSource};
use support::{Api, Caller, SeedTest, TreeSpec, count_statements, get, listening_content};
use uuid::Uuid;

async fn add_test(api: &Api, owner: Uuid) {
    let spec = TreeSpec::default();
    let file = api.db.insert_audio_file(owner, "part.wav").await;
    let mut content = listening_content(&spec, &[(1, file)]);
    content.transcripts = vec![Transcript {
        part: 1,
        source: TranscriptSource::Book,
        revision: 1,
        sentences: vec![Sentence {
            text: "A walrus.".to_owned(),
            speaker: None,
            start_ms: Some(1_000),
            end_ms: Some(2_000),
            underlined: false,
            words: Vec::new(),
        }],
    }];
    let seeded = api
        .seed_content(
            owner,
            &SeedTest::new("Walrus", &spec),
            &content,
            vec![(1, file)],
        )
        .await;
    let mut tx = api.db.pool.begin().await.unwrap();
    content::store::tree::lock_version(&mut tx, api.db.ctx(), owner, seeded.version_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE tests SET state = 'complete' WHERE id = $1")
        .bind(seeded.test_id)
        .execute(&api.db.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn f07_r05_the_statements_do_not_grow_with_the_sections() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let path = format!(
        "/internal/v1/transcripts/search?user_id={}&word=walrus",
        owner.user_id
    );
    let search = || api.send(api.as_service(get(&path), "learning"));

    add_test(&api, owner.user_id).await;
    let (one, few) = count_statements(search()).await;
    for _ in 0..3 {
        add_test(&api, owner.user_id).await;
    }
    let (four, many) = count_statements(search()).await;

    assert_eq!(one.json()["items"].as_array().unwrap().len(), 1);
    assert_eq!(four.json()["items"].as_array().unwrap().len(), 4);
    assert!(few > 0, "the counter must see the statements");
    assert_eq!(few, many);
}
