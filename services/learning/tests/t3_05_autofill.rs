//! The background fill of empty card fields (F07-R01, R07).

use learning::ai_media::fake::FillBehaviour;
use learning::ai_media::{AiMediaError, Filled};
use learning::autofill;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::support::Api;
use crate::support::cards::{api, delete, field, make, patch, path, post, read, word};

const ALL_FIELDS: [&str; 10] = [
    "pos",
    "ipa_uk",
    "ipa_us",
    "meaning_vi",
    "meaning_en",
    "word_family",
    "paraphrases",
    "collocations",
    "topic",
    "cefr",
];

fn filled(known: bool, fields: Value) -> FillBehaviour {
    FillBehaviour::Done(Filled {
        known,
        fields: fields.as_object().unwrap().clone(),
    })
}

fn everything() -> FillBehaviour {
    filled(
        true,
        json!({
            "pos": "noun",
            "ipa_uk": "uk",
            "ipa_us": "us",
            "meaning_vi": "vi meaning",
            "meaning_en": "en meaning",
            "word_family": ["family"],
            "paraphrases": ["paraphrase"],
            "collocations": ["a collocation"],
            "topic": "education",
            "cefr": "B2",
        }),
    )
}

/// Seconds after which a pending job is asked about again.
const NEXT_POLL: i64 = 5;

/// Makes the job of every waiting card and reads its answer.
async fn fill(api: &Api) {
    autofill::run_once(&api.state).await;
    api.clock.advance(NEXT_POLL);
    autofill::run_once(&api.state).await;
}

/// `(attempts, seconds until the next try)` of the only waiting card.
async fn waiting(api: &Api) -> (i32, i64) {
    let (attempts, next_at): (i32, OffsetDateTime) =
        sqlx::query_as("SELECT attempts, next_at FROM card_autofill")
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    let seconds = (next_at - api.now()).as_seconds_f64().round() as i64;
    (attempts, seconds)
}

async fn rows(api: &Api) -> i64 {
    api.db.count("SELECT count(*) FROM card_autofill").await
}

#[tokio::test]
async fn f07_r07_fill_never_overwrites_the_learner() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = make(
        &api,
        user,
        json!({"headword": "zzyzzq", "context": {"sentence": "A zzyzzq here.", "source_kind": "manual"}}),
    )
    .await;
    api.ai_media.behave_fill(FillBehaviour::Pending);
    assert_eq!(autofill::run_once(&api.state).await.started, 1);
    let jobs = api.ai_media.fill_jobs();
    let job = &jobs[0];
    assert_eq!(job.user_id, user);
    assert_eq!(json!(job.card_id), card["id"]);
    assert_eq!(job.word, "zzyzzq");
    assert_eq!(job.context.as_deref(), Some("A zzyzzq here."));
    assert_eq!(
        (&job.pos, &job.meaning_en, &job.meaning_vi),
        (&None, &None, &None)
    );
    assert_eq!(job.want, ALL_FIELDS, "never the note");
    assert!(
        job.dedupe_key
            .starts_with(&format!("vocab.autofill:{user}:{}:", job.card_id)),
        "{}",
        job.dedupe_key
    );

    // While the job runs the learner writes one field and clears another.
    let reply = patch(
        &api,
        user,
        &path(&card),
        &json!({"ops": [
            {"field": "meaning_en", "base_revision": 0, "value": "mine"},
            {"field": "cefr", "base_revision": 0, "value": "C1"},
        ]}),
    )
    .await;
    assert_eq!(reply.status, 200);
    let cleared = patch(
        &api,
        user,
        &path(&card),
        &json!({"ops": [{"field": "cefr", "base_revision": 1, "value": null}]}),
    )
    .await;
    assert_eq!(cleared.status, 200);

    api.ai_media.behave_fill(everything());
    api.clock.advance(NEXT_POLL);
    assert_eq!(autofill::run_once(&api.state).await.filled, 1);

    let after = read(&api, user, &card).await;
    assert_eq!(after["autofill"], "idle");
    assert_eq!(after["meaning"], json!({"vi": "vi meaning", "en": "mine"}));
    assert_eq!(after["cefr"], Value::Null, "a cleared field stays empty");
    assert_eq!(after["pos"], "noun");
    assert_eq!(after["paraphrases"], json!(["paraphrase"]));
    assert_eq!(after["collocations"], json!(["a collocation"]));
    assert_eq!(after["topic"], "education");
    assert_eq!(after["note"], Value::Null);
    assert_eq!(after["revision"], cleared.json()["card"]["revision"]);
    assert_eq!(field(&after, "meaning_en").unwrap()["source"], "user");
    assert_eq!(field(&after, "cefr").unwrap()["source"], "user");
    assert_eq!(
        field(&after, "meaning_vi").unwrap(),
        &json!({"field": "meaning_vi", "source": "ai", "revision": 0, "can_restore": false})
    );
    assert_eq!(rows(&api).await, 0);

    // An edit made from before the fill arrived still wins.
    let late = patch(
        &api,
        user,
        &path(&card),
        &json!({"ops": [{"field": "meaning_vi", "base_revision": 0, "value": "my own"}]}),
    )
    .await;
    assert_eq!(late.json()["conflicts"], json!([]));
    assert_eq!(late.json()["card"]["meaning"]["vi"], "my own");
}

#[tokio::test]
async fn f07_r07_only_empty_wanted_fields_with_usable_values_are_written() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    api.ai_media.behave_fill(filled(
        true,
        json!({
            "pos": "verb",
            "ipa_uk": "other",
            "meaning_en": "m".repeat(501),
            "topic": "cooking",
            "word_family": [],
            "paraphrases": ["keeper"],
            "collocations": "not a list",
            "note": "from the model",
            "headword": "changed",
        }),
    ));
    fill(&api).await;

    let jobs = api.ai_media.fill_jobs();
    let wanted = &jobs[0].want;
    for filled_already in ["pos", "ipa_uk", "meaning_vi"] {
        assert!(!wanted.contains(&filled_already), "{wanted:?}");
    }
    assert_eq!(jobs[0].pos.as_deref(), Some("noun"));
    assert!(jobs[0].meaning_vi.is_some());

    let after = read(&api, user, &card).await;
    assert_eq!(after["paraphrases"], json!(["keeper"]));
    assert_eq!(
        (&after["pos"], &after["ipa_uk"]),
        (&card["pos"], &card["ipa_uk"])
    );
    assert_eq!(after["meaning"], card["meaning"]);
    assert_eq!(after["collocations"], json!([]));
    assert_eq!(after["topic"], Value::Null);
    assert_eq!(after["note"], Value::Null);
    assert_eq!(after["headword"], "curator");
    assert_eq!(after["autofill"], "idle");
    assert!(field(&after, "topic").is_none());
}

#[tokio::test]
async fn f07_r01_ai_down_keeps_the_word_and_fills_later() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    api.ai_media
        .behave_fill(FillBehaviour::Create(AiMediaError::Unavailable));
    autofill::run_once(&api.state).await;
    assert_eq!(waiting(&api).await, (1, 30));
    autofill::run_once(&api.state).await;
    assert_eq!(waiting(&api).await.0, 1, "not before its time");
    api.clock.advance(30);
    autofill::run_once(&api.state).await;
    assert_eq!(waiting(&api).await, (2, 60));
    assert_eq!(read(&api, user, &card).await["autofill"], "pending");

    let quota = AiMediaError::QuotaExceeded {
        retry_after: std::time::Duration::from_secs(120),
    };
    api.ai_media.behave_fill(FillBehaviour::Create(quota));
    api.clock.advance(60);
    autofill::run_once(&api.state).await;
    assert_eq!(waiting(&api).await, (2, 120), "a 429 is no try");

    api.ai_media.behave_fill(everything());
    api.clock.advance(120);
    fill(&api).await;
    let after = read(&api, user, &card).await;
    assert_eq!(after["autofill"], "idle");
    assert_eq!(after["paraphrases"], json!(["paraphrase"]));
}

#[tokio::test]
async fn f07_r01_a_job_that_cannot_be_made_or_read_gives_up_after_ten_tries() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    api.ai_media
        .behave_fill(FillBehaviour::Result(AiMediaError::Unavailable));
    autofill::run_once(&api.state).await;
    let mut failed = 0;
    for _ in 0..10 {
        assert_eq!(rows(&api).await, 1);
        api.clock.advance(3600);
        failed += autofill::run_once(&api.state).await.failed;
    }
    assert_eq!((failed, rows(&api).await), (1, 0));
    assert_eq!(api.ai_media.fill_jobs().len(), 1, "the job was made once");
    assert_eq!(read(&api, user, &card).await["autofill"], "failed");
}

#[tokio::test]
async fn f07_r01_a_failed_fill_keeps_the_word_and_can_be_asked_again() {
    for behaviour in [FillBehaviour::Failed, FillBehaviour::Empty] {
        let api = api().await;
        let user = Uuid::now_v7();
        let card = word(&api, user, "curator").await;
        let autofill_path = format!("{}/autofill", path(&card));
        api.ai_media.behave_fill(behaviour.clone());

        // Already pending: nothing new.
        let again = post(&api, user, &autofill_path, &json!({})).await;
        assert_eq!(
            (again.status, again.json()),
            (202, json!({"state": "pending"}))
        );
        assert_eq!(rows(&api).await, 1);

        fill(&api).await;
        let after = read(&api, user, &card).await;
        assert_eq!(after["autofill"], "failed", "{behaviour:?}");
        assert_eq!(after["meaning"], card["meaning"]);
        assert_eq!(rows(&api).await, 0);

        let retry = post(&api, user, &autofill_path, &json!({})).await;
        assert_eq!(
            (retry.status, retry.json()),
            (202, json!({"state": "pending"}))
        );
        api.ai_media.behave_fill(everything());
        fill(&api).await;
        assert_eq!(read(&api, user, &card).await["autofill"], "idle");
        let jobs = api.ai_media.fill_jobs();
        assert_ne!(jobs[0].dedupe_key, jobs[1].dedupe_key);
        assert_ne!(jobs[0].idempotency_key, jobs[1].idempotency_key);
    }
}

#[tokio::test]
async fn f07_r01_an_unknown_word_or_a_full_card_ends_the_fill() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "zzyzzq").await;
    api.ai_media.behave_fill(filled(false, json!({})));
    fill(&api).await;
    assert_eq!(read(&api, user, &card).await["autofill"], "idle");

    // Once nothing is wanted no job is made.
    let ops: Vec<Value> = [
        ("pos", json!("noun")),
        ("ipa_uk", json!("a")),
        ("ipa_us", json!("a")),
        ("meaning_vi", json!("a")),
        ("meaning_en", json!("a")),
        ("word_family", json!(["a"])),
        ("paraphrases", json!(["a"])),
        ("collocations", json!(["a"])),
        ("topic", json!("general")),
        ("cefr", json!("A1")),
    ]
    .into_iter()
    .map(|(name, value)| json!({"field": name, "base_revision": 0, "value": value}))
    .collect();
    assert_eq!(
        patch(&api, user, &path(&card), &json!({"ops": ops}))
            .await
            .status,
        200
    );
    let asked = post(&api, user, &format!("{}/autofill", path(&card)), &json!({})).await;
    assert_eq!(asked.status, 202);
    autofill::run_once(&api.state).await;
    assert_eq!(api.ai_media.fill_jobs().len(), 1, "no second job");
    assert_eq!(read(&api, user, &card).await["autofill"], "idle");
    assert_eq!(rows(&api).await, 0);
}

#[tokio::test]
async fn f07_r07_a_deleted_card_is_not_filled() {
    let api = api().await;
    let user = Uuid::now_v7();
    let card = word(&api, user, "curator").await;
    api.ai_media.behave_fill(everything());
    autofill::run_once(&api.state).await;
    assert_eq!(
        delete(&api, user, &format!("{}?revision=1", path(&card)))
            .await
            .status,
        204
    );
    api.clock.advance(NEXT_POLL);
    autofill::run_once(&api.state).await;
    assert_eq!(rows(&api).await, 0);
    let back = post(&api, user, &format!("{}/restore", path(&card)), &json!({})).await;
    assert_eq!(back.json()["autofill"], "idle");
    assert_eq!(back.json()["paraphrases"], json!([]));

    // Deleted before the job was made: none is.
    let second = word(&api, user, "receive").await;
    delete(&api, user, &format!("{}?revision=1", path(&second))).await;
    let made = api.ai_media.fill_jobs().len();
    autofill::run_once(&api.state).await;
    assert_eq!(api.ai_media.fill_jobs().len(), made);
    assert_eq!(rows(&api).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f07_r01_one_long_import_does_not_block_others() {
    let api = api().await;
    let (long, short) = (Uuid::now_v7(), Uuid::now_v7());
    for number in 0..40 {
        word(&api, long, &format!("word-{number}")).await;
    }
    api.clock.advance(1);
    word(&api, short, "curator").await;

    let jobs_of = |user: Uuid| {
        api.ai_media
            .fill_jobs()
            .iter()
            .filter(|job| job.user_id == user)
            .count()
    };
    assert_eq!(autofill::run_once(&api.state).await.started, 6);
    assert_eq!((jobs_of(long), jobs_of(short)), (5, 1));
    api.clock.advance(NEXT_POLL);
    assert_eq!(
        autofill::run_once(&api.state).await.started,
        0,
        "five in flight"
    );

    // Two sweeps at once: no card gets two jobs and the limit holds.
    let third = Uuid::now_v7();
    for number in 0..12 {
        word(&api, third, &format!("other-{number}")).await;
    }
    let (one, two) = tokio::join!(
        autofill::run_once(&api.state),
        autofill::run_once(&api.state)
    );
    assert_eq!(one.started + two.started, 5);
    assert_eq!(jobs_of(third), 5);
    let mut cards: Vec<Uuid> = api
        .ai_media
        .fill_jobs()
        .iter()
        .map(|job| job.card_id)
        .collect();
    cards.sort_unstable();
    cards.dedup();
    assert_eq!(cards.len(), api.ai_media.fill_jobs().len());

    // A finished job makes room for the next card.
    api.ai_media.behave_fill(everything());
    api.clock.advance(NEXT_POLL);
    autofill::run_once(&api.state).await;
    assert_eq!(jobs_of(long), 10);
}
