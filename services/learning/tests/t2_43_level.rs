//! The Listening level, the placement check and the suggested AI lessons (F10-R01, F03-R04).

#![cfg(test)]

use crate::support;

use learning::ai_media::AiMediaError;
use learning::ai_media::fake::ComposeBehaviour;
use learning::content::AudioState;
use learning::content::fake::FakeContent;
use serde_json::{Value, json};
use support::Api;
use uuid::Uuid;

fn key() -> String {
    Uuid::now_v7().to_string()
}

async fn place(api: &Api, user: Uuid, body: &Value) -> support::Reply {
    api.post_as(user, "/api/v1/listening/placement", body, Some(&key()))
        .await
}

fn answers(results: [&str; 3]) -> Value {
    json!({"answers": [
        {"step": 1, "result": results[0]},
        {"step": 2, "result": results[1]},
        {"step": 3, "result": results[2]},
    ]})
}

async fn level(api: &Api, user: Uuid) -> Value {
    api.get_as(user, "/api/v1/listening/level").await.json()
}

#[tokio::test]
async fn f10_r01_default_level_is_1_without_a_row() {
    let api = Api::new().await;
    let body = level(&api, Uuid::now_v7()).await;
    assert_eq!(
        body,
        json!({"level": 1, "open_part": 1, "reason": "DEFAULT_LEVEL", "placed_at": null})
    );
    let unauth = api
        .send(
            axum::http::Request::get("/api/v1/listening/level")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(unauth.status, 401);
}

#[tokio::test]
async fn f10_r01_skip_gives_level_1_and_placement_can_be_redone() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let skipped = place(&api, user, &json!({"skip": true})).await;
    assert_eq!(skipped.status, 200);
    assert_eq!(skipped.json()["level"], 1);
    assert_eq!(skipped.json()["reason"], "SKIPPED");
    assert!(skipped.json()["placed_at"].is_string());
    let placed = place(&api, user, &answers(["yes", "yes", "partly"])).await;
    assert_eq!(placed.status, 200);
    assert_eq!(placed.json()["level"], 3);
    assert_eq!(placed.json()["reason"], "PLACED");
    assert_eq!(level(&api, user).await["level"], 3);
    let again = place(&api, user, &json!({"skip": true})).await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json()["level"], 1);
    assert_eq!(level(&api, user).await["reason"], "SKIPPED");
    assert_eq!(
        api.db.count("SELECT count(*) FROM listening_levels").await,
        1
    );
}

#[tokio::test]
async fn f10_r01_placement_maps_answers_to_levels() {
    let api = Api::new().await;
    for (results, want) in [
        (["yes", "yes", "yes"], 4),
        (["yes", "yes", "partly"], 3),
        (["yes", "partly", "yes"], 2),
        (["no", "yes", "yes"], 1),
        (["partly", "partly", "partly"], 1),
    ] {
        let reply = place(&api, Uuid::now_v7(), &answers(results)).await;
        assert_eq!(reply.json()["level"], want, "{results:?}");
    }
}

#[tokio::test]
async fn f10_r01_placement_body_is_checked() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let good = answers(["yes", "yes", "yes"])["answers"].clone();
    let cases = [
        json!({"skip": true, "answers": good}),
        json!({"answers": [{"step": 1, "result": "yes"}, {"step": 2, "result": "yes"}]}),
        json!({"answers": [
            {"step": 1, "result": "yes"}, {"step": 1, "result": "yes"}, {"step": 3, "result": "yes"}]}),
        json!({"answers": [
            {"step": 1, "result": "yes"}, {"step": 2, "result": "yes"}, {"step": 4, "result": "yes"}]}),
        json!({"answers": [
            {"step": 1, "result": "maybe"}, {"step": 2, "result": "yes"}, {"step": 3, "result": "yes"}]}),
        json!({"answers": [
            {"step": 1, "result": "yes", "x": 1}, {"step": 2, "result": "yes"}, {"step": 3, "result": "yes"}]}),
        json!({"skip": true, "extra": 1}),
        json!({"skip": false}),
        json!({}),
    ];
    for body in cases {
        let reply = place(&api, user, &body).await;
        assert_eq!(reply.status, 422, "{body}");
        assert_eq!(reply.code(), "VALIDATION_FAILED");
        assert!(
            reply.json()["errors"]
                .as_array()
                .is_some_and(|e| !e.is_empty())
        );
    }
    assert_eq!(
        api.db.count("SELECT count(*) FROM listening_levels").await,
        0
    );
    let no_key = api
        .post_as(
            user,
            "/api/v1/listening/placement",
            &json!({"skip": true}),
            None,
        )
        .await;
    assert_eq!(no_key.status, 400);
}

#[tokio::test]
async fn f10_r01_level_is_per_user() {
    let api = Api::new().await;
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    place(&api, a, &answers(["yes", "yes", "yes"])).await;
    assert_eq!(level(&api, a).await["level"], 4);
    assert_eq!(level(&api, b).await["level"], 1);
}

#[tokio::test]
async fn f03_r04_suggested_lists_ai_lessons_of_the_level_with_their_label() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    place(&api, user, &answers(["yes", "partly", "no"])).await;
    for (level, title) in [(1, "One"), (2, "Two A"), (2, "Two B"), (2, "Two C")] {
        api.content
            .add_candidate(user, FakeContent::lesson(level, title, AudioState::Missing));
    }
    api.content.add_candidate(
        Uuid::now_v7(),
        FakeContent::lesson(2, "Someone else", AudioState::Ready),
    );
    let reply = api.get_as(user, "/api/v1/listening/suggested").await;
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(body["level"], 2);
    assert_eq!(body["composing"], false);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    for item in items {
        assert_eq!(item["source"], "ai_made");
        assert_eq!(item["level"], 2);
        assert_eq!(item["audio"], "missing");
        assert_ne!(item["title"], "Someone else");
    }
    assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
    let one = api
        .get_as(user, "/api/v1/listening/suggested?limit=1")
        .await
        .json();
    assert_eq!(one["items"].as_array().unwrap().len(), 1);
    assert_eq!(one["composing"], false);
    for bad in ["0", "11", "x"] {
        let reply = api
            .get_as(user, &format!("/api/v1/listening/suggested?limit={bad}"))
            .await;
        assert_eq!(reply.status, 422, "{bad}");
    }
    assert!(api.ai_media.compose_jobs().is_empty());
}

#[tokio::test]
async fn f03_r04_suggested_asks_for_a_lesson_when_there_is_none() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let body = api.get_as(user, "/api/v1/listening/suggested").await.json();
    assert_eq!(body["items"], json!([]));
    assert_eq!(body["composing"], true);
    let jobs = api.ai_media.compose_jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!(
        (jobs[0].user_id, jobs[0].level, jobs[0].accent),
        (user, 1, "british")
    );
    let row: (String, bool) =
        sqlx::query_as("SELECT state, job_id IS NOT NULL FROM lesson_requests WHERE user_id = $1")
            .bind(user)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(row, ("requested".to_owned(), true));
    // The job is still running: the next call makes no second one.
    let again = api.get_as(user, "/api/v1/listening/suggested").await.json();
    assert_eq!(again["composing"], true);
    assert_eq!(api.ai_media.compose_jobs().len(), 1);
}

#[tokio::test]
async fn f03_r04_two_parallel_calls_make_one_request() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    let calls = (0..10).map(|_| api.get_as(user, "/api/v1/listening/suggested"));
    let replies = futures_util::future::join_all(calls).await;
    assert!(replies.iter().all(|reply| reply.status == 200));
    assert_eq!(api.ai_media.compose_jobs().len(), 1);
    assert_eq!(
        api.db.count("SELECT count(*) FROM lesson_requests").await,
        1
    );
}

#[tokio::test]
async fn f03_r04_a_finished_lesson_is_stored_once_and_listed() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    api.content
        .add_candidate(user, FakeContent::lesson(1, "Older", AudioState::Ready));
    let first = api.get_as(user, "/api/v1/listening/suggested").await.json();
    assert_eq!(first["composing"], true);
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    api.ai_media.behave_compose(ComposeBehaviour::Lesson(
        json!({"origin": "ai_composed", "level": 1, "title": "Booking a room"}),
    ));
    let second = api.get_as(user, "/api/v1/listening/suggested").await.json();
    assert_eq!(second["composing"], false);
    let titles: Vec<&str> = second["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["title"].as_str())
        .collect();
    assert!(titles.contains(&"Booking a room"), "{titles:?}");
    let stored = api.content.stored();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].0, user);
    let job_id: Uuid = sqlx::query_scalar("SELECT job_id FROM lesson_requests")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(stored[0].1, job_id);
    // A repeat of the whole call stores nothing twice and asks for nothing.
    let third = api.get_as(user, "/api/v1/listening/suggested").await.json();
    assert_eq!(third["composing"], false);
    assert_eq!(api.content.stored().len(), 1);
    assert_eq!(api.ai_media.compose_jobs().len(), 1);
    let state: String = sqlx::query_scalar("SELECT state FROM lesson_requests")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(state, "stored");
}

#[tokio::test]
async fn f03_r04_failures_and_limits_of_composing() {
    // A model with no usable lesson, and a failed job: nothing new for an hour.
    for behaviour in [ComposeBehaviour::Empty, ComposeBehaviour::Failed] {
        let api = Api::new().await;
        let user = Uuid::now_v7();
        api.get_as(user, "/api/v1/listening/suggested").await;
        api.ai_media.behave_compose(behaviour);
        let failed = api.get_as(user, "/api/v1/listening/suggested").await.json();
        assert_eq!(failed["composing"], false);
        let state: String = sqlx::query_scalar("SELECT state FROM lesson_requests")
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
        assert_eq!(state, "failed");
        api.clock.advance(1800);
        api.get_as(user, "/api/v1/listening/suggested").await;
        assert_eq!(api.ai_media.compose_jobs().len(), 1);
        api.clock.advance(1800 + 5);
        let later = api.get_as(user, "/api/v1/listening/suggested").await.json();
        assert_eq!(later["composing"], true);
        assert_eq!(api.ai_media.compose_jobs().len(), 2);
        assert_eq!(api.ai_media.compose_jobs()[1].accent, "american");
    }
    // Three requests today: the fourth call asks for nothing.
    let api = Api::new().await;
    let user = Uuid::now_v7();
    for level in 1..=3 {
        sqlx::query(
            "INSERT INTO lesson_requests (id, user_id, level, state, created_at, updated_at) \
             VALUES ($1, $2, $3, 'stored', $4, $4)",
        )
        .bind(Uuid::now_v7())
        .bind(user)
        .bind(level)
        .bind(api.now())
        .execute(&api.db.pool)
        .await
        .unwrap();
    }
    let body = api.get_as(user, "/api/v1/listening/suggested").await;
    assert_eq!(body.status, 200);
    assert_eq!(body.json()["composing"], false);
    assert!(api.ai_media.compose_jobs().is_empty());
    // The quota is used up, or ai-media is down: 200, no error.
    for error in [
        AiMediaError::QuotaExceeded {
            retry_after: std::time::Duration::from_secs(60),
        },
        AiMediaError::Unavailable,
    ] {
        let api = Api::new().await;
        api.ai_media.behave_compose(ComposeBehaviour::Create(error));
        let reply = api
            .get_as(Uuid::now_v7(), "/api/v1/listening/suggested")
            .await;
        assert_eq!(reply.status, 200);
        assert_eq!(reply.json()["composing"], false);
        let state: String = sqlx::query_scalar("SELECT state FROM lesson_requests")
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
        assert_eq!(state, "failed");
    }
    let api = Api::without_ai_media().await;
    let reply = api
        .get_as(Uuid::now_v7(), "/api/v1/listening/suggested")
        .await;
    assert_eq!(
        (reply.status, reply.json()["composing"].clone()),
        (200, json!(false))
    );
    // A request older than 30 minutes expires; one with no job after 2 minutes too.
    let api = Api::new().await;
    let user = Uuid::now_v7();
    api.get_as(user, "/api/v1/listening/suggested").await;
    api.clock.advance(31 * 60);
    api.get_as(user, "/api/v1/listening/suggested").await;
    let states: Vec<String> =
        sqlx::query_scalar("SELECT state FROM lesson_requests ORDER BY created_at")
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(states, ["expired", "requested"]);
}

#[tokio::test]
async fn f03_r04_content_down_answers_503_with_retry_after() {
    let api = Api::new().await;
    api.content.candidates_down(true);
    let reply = api
        .get_as(Uuid::now_v7(), "/api/v1/listening/suggested")
        .await;
    assert_eq!(reply.status, 503);
    assert_eq!(reply.header("retry-after").as_deref(), Some("5"));
    assert!(api.ai_media.compose_jobs().is_empty());
}

#[tokio::test]
async fn f03_r04_a_lesson_that_cannot_be_stored_is_tried_again() {
    let api = Api::new().await;
    let user = Uuid::now_v7();
    api.get_as(user, "/api/v1/listening/suggested").await;
    api.ai_media.behave_compose(ComposeBehaviour::Lesson(
        json!({"level": 1, "title": "Later"}),
    ));
    api.content.create_down(true);
    let down = api.get_as(user, "/api/v1/listening/suggested").await.json();
    assert_eq!(down["composing"], true);
    assert!(api.content.stored().is_empty());
    api.content.create_down(false);
    api.get_as(user, "/api/v1/listening/suggested").await;
    assert_eq!(api.content.stored().len(), 1);
}
