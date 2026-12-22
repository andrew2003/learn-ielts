//! The study plan, chosen or suggested, and the minutes of today's session (F10-R12).

#![cfg(test)]

use common::db::{
    ProvisionRequest, Service, ServiceCredential, connect_with, provision, run_migrations,
    run_service_migrations, shared_migrator,
};
use learning::identity::fake::FakeIdentity;
use learning::identity::{Bands, Profile};
use serde_json::{Value, json};
use test_support::postgres::TestDatabase;
use time::macros::date;
use uuid::Uuid;

use crate::support::daily::{VN, new_key, seed_wrongs, standard};
use crate::support::grammar_sessions::at;
use crate::support::{Api, Reply};

const PLAN: &str = "/api/v1/study-plan";
const DAILY: &str = "/api/v1/daily-session";
const REBUILD: &str = "/api/v1/daily-session/rebuild";
/// 10 March 2027 in Vietnam.
const NOW: &str = "2027-03-10T03:00:00Z";

async fn api() -> Api {
    let api = Api::new().await;
    api.clock.set(at(NOW));
    api
}

fn overall(band: f32) -> Bands {
    Bands {
        overall: Some(band),
        listening: None,
    }
}

fn listening(band: f32) -> Bands {
    Bands {
        overall: None,
        listening: Some(band),
    }
}

/// A profile with declared bands and neither minutes nor days chosen.
fn declared(current: Bands, target: Bands) -> Profile {
    let mut profile = FakeIdentity::profile_of(1, VN, 20);
    profile.current_band = current;
    profile.target_band = target;
    profile.chosen_minutes = false;
    profile.chosen_days = false;
    profile
}

/// A new learner whose profile is this.
fn learner(api: &Api, profile: Profile) -> Uuid {
    api.identity.answer(profile);
    Uuid::now_v7()
}

async fn plan(api: &Api, user: Uuid) -> Value {
    let reply = api.get_as(user, PLAN).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

async fn save(api: &Api, user: Uuid, body: &Value) -> Reply {
    api.put_as(user, PLAN, body, Some(&new_key())).await
}

fn shape(plan: &Value) -> (i64, i64, String) {
    (
        plan["sessions_per_week"].as_i64().unwrap(),
        plan["minutes"].as_i64().unwrap(),
        plan["source"].as_str().unwrap().to_owned(),
    )
}

fn suggested(sessions: i64, minutes: i64) -> (i64, i64, String) {
    (sessions, minutes, "suggested".to_owned())
}

fn chosen(sessions: i64, minutes: i64) -> (i64, i64, String) {
    (sessions, minutes, "user".to_owned())
}

fn field_errors(reply: &Reply) -> Vec<(String, String)> {
    assert_eq!(reply.status, 422, "{}", reply.text());
    reply.json()["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|error| {
            (
                error["field"].as_str().unwrap().to_owned(),
                error["code"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn f10_r12_saved_then_profile_then_suggested() {
    let api = api().await;

    let user = learner(&api, declared(overall(5.0), overall(6.5)));
    let body = plan(&api, user).await;
    assert_eq!(shape(&body), suggested(6, 45));
    assert_eq!(
        body["reasons"],
        json!([{"code": "GAP_TO_TARGET", "params": {}}])
    );
    assert_eq!(body["warnings"], json!([]));
    assert_eq!(body["target_date"], Value::Null);

    let user = learner(&api, declared(listening(5.0), listening(5.5)));
    let body = plan(&api, user).await;
    assert_eq!(shape(&body), suggested(4, 30));
    assert_eq!(
        body["reasons"],
        json!([{"code": "GAP_TO_TARGET", "params": {"skill": "listening"}}])
    );

    let mut one = declared(overall(5.0), overall(6.5));
    one.chosen_minutes = true;
    one.minutes_per_day = 25;
    let user = learner(&api, one);
    let body = plan(&api, user).await;
    assert_eq!(
        shape(&body),
        suggested(6, 25),
        "only the minutes are chosen"
    );
    assert_eq!(body["reasons"][0]["code"], "GAP_TO_TARGET");

    let mut both = declared(overall(5.0), overall(7.0));
    both.chosen_minutes = true;
    both.chosen_days = true;
    both.minutes_per_day = 25;
    both.days_per_week = 3;
    both.exam_date = Some(date!(2027 - 03 - 20));
    let user = learner(&api, both);
    let body = plan(&api, user).await;
    assert_eq!(shape(&body), chosen(3, 25));
    assert_eq!(
        body["reasons"],
        json!([]),
        "no sessions added to a chosen number"
    );
    assert_eq!(
        body["warnings"],
        json!([{"code": "TARGET_FAR", "params": {}}])
    );
    assert_eq!(body["target_date"], "2027-03-20");

    let reply = save(&api, user, &json!({"sessions_per_week": 2, "minutes": 10})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let saved = reply.json();
    assert_eq!(shape(&saved), chosen(2, 10));
    assert_eq!(saved["reasons"], json!([]));
    assert_eq!(saved["warnings"][0]["code"], "TARGET_FAR");
    assert_eq!(
        saved["target_date"], "2027-03-20",
        "the exam date of the profile"
    );
    assert_eq!(plan(&api, user).await, saved);

    let reply = save(
        &api,
        user,
        &json!({"sessions_per_week": 2, "minutes": 10, "target_date": "2027-06-01"}),
    )
    .await;
    assert_eq!(reply.json()["target_date"], "2027-06-01");

    let mut past = declared(overall(5.0), overall(6.0));
    past.exam_date = Some(date!(2027 - 03 - 09));
    let user = learner(&api, past);
    assert_eq!(plan(&api, user).await["target_date"], Value::Null);
}

#[tokio::test]
async fn f10_r12_a_low_band_starts_with_four_weeks_of_foundation() {
    let api = api().await;
    let user = learner(&api, declared(overall(3.5), overall(5.0)));
    let body = plan(&api, user).await;
    assert_eq!(shape(&body), suggested(5, 20));
    assert_eq!(
        body["reasons"],
        json!([{"code": "BELOW_BAND_4", "params": {}}])
    );

    sqlx::query(
        "INSERT INTO daily_sessions (session_id, user_id, study_date, tz, minutes_planned, light, \
         version, state, created_at, updated_at) \
         VALUES ($1, $2, '2027-02-10', 'Asia/Ho_Chi_Minh', 20, false, 1, 'planned', now(), now())",
    )
    .bind(Uuid::now_v7())
    .bind(user)
    .execute(&api.db.pool)
    .await
    .unwrap();
    let body = plan(&api, user).await;
    assert_eq!(
        shape(&body),
        suggested(6, 45),
        "28 days after the first session"
    );
    assert_eq!(body["reasons"][0]["code"], "GAP_TO_TARGET");
}

#[tokio::test]
async fn f10_r12_put_validates_and_replays() {
    let api = api().await;
    let user = learner(&api, declared(overall(5.0), overall(6.0)));
    let other = Uuid::now_v7();

    for (body, field, code) in [
        (
            json!({"sessions_per_week": 0, "minutes": 30}),
            "sessions_per_week",
            "INVALID",
        ),
        (
            json!({"sessions_per_week": 15, "minutes": 30}),
            "sessions_per_week",
            "INVALID",
        ),
        (
            json!({"sessions_per_week": 3, "minutes": 4}),
            "minutes",
            "INVALID",
        ),
        (
            json!({"sessions_per_week": 3, "minutes": 241}),
            "minutes",
            "INVALID",
        ),
        (
            json!({"sessions_per_week": 3.5, "minutes": 30}),
            "sessions_per_week",
            "INVALID",
        ),
        (json!({"minutes": 30}), "sessions_per_week", "REQUIRED"),
        (json!({"sessions_per_week": 3}), "minutes", "REQUIRED"),
        (
            json!({"sessions_per_week": 3, "minutes": 30, "target_date": "2027-03-09"}),
            "target_date",
            "IN_PAST",
        ),
        (
            json!({"sessions_per_week": 3, "minutes": 30, "target_date": "2027-02-30"}),
            "target_date",
            "INVALID",
        ),
        (
            json!({"sessions_per_week": 3, "minutes": 30, "target_date": "+027-03-10"}),
            "target_date",
            "INVALID",
        ),
        (
            json!({"sessions_per_week": 3, "minutes": 30, "target_date": 5}),
            "target_date",
            "INVALID",
        ),
        (
            json!({"sessions_per_week": 3, "minutes": 30, "user_id": other}),
            "user_id",
            "UNKNOWN_FIELD",
        ),
    ] {
        let reply = save(&api, user, &body).await;
        assert_eq!(
            field_errors(&reply),
            [(field.to_owned(), code.to_owned())],
            "{body}"
        );
    }
    let rows = "SELECT count(*) FROM study_plans";
    assert_eq!(api.db.count(rows).await, 0);

    let edges = json!({"sessions_per_week": 14, "minutes": 240, "target_date": "2027-03-10"});
    let reply = save(&api, user, &edges).await;
    assert_eq!(
        reply.status,
        200,
        "today is not in the past: {}",
        reply.text()
    );
    let low = json!({"sessions_per_week": 1, "minutes": 5, "target_date": null});
    assert_eq!(save(&api, user, &low).await.status, 200);

    let without = api.put_as(user, PLAN, &low, None).await;
    assert_eq!(without.status, 400);
    assert_eq!(without.code(), "IDEMPOTENCY_KEY_REQUIRED");

    let key = new_key();
    let body = json!({"sessions_per_week": 5, "minutes": 30});
    let first = api.put_as(user, PLAN, &body, Some(&key)).await;
    assert_eq!(first.status, 200, "{}", first.text());
    save(&api, user, &low).await;
    let again = api.put_as(user, PLAN, &body, Some(&key)).await;
    assert_eq!(again.json(), first.json());
    assert_eq!(again.header("idempotent-replayed").as_deref(), Some("true"));
    assert_eq!(
        shape(&plan(&api, user).await),
        chosen(1, 5),
        "not saved again"
    );
    let changed = api.put_as(user, PLAN, &low, Some(&key)).await;
    assert_eq!(changed.status, 422);
    assert_eq!(changed.code(), "IDEMPOTENCY_MISMATCH");

    assert_eq!(shape(&plan(&api, other).await), suggested(5, 30));
    let reply = save(&api, other, &json!({"sessions_per_week": 7, "minutes": 60})).await;
    assert_eq!(reply.status, 200);
    assert_eq!(shape(&plan(&api, user).await), chosen(1, 5));
    assert_eq!(api.db.count(rows).await, 2);
}

/// A learner with a repeated article error, so that a longer day has more in it.
async fn busy(api: &Api) -> Uuid {
    let user = Uuid::now_v7();
    seed_wrongs(
        api,
        user,
        "GR-2-04",
        "ART-01",
        &[
            "2027-03-06T03:00:00Z",
            "2027-03-08T03:00:00Z",
            "2027-03-10T01:00:00Z",
        ],
    )
    .await;
    user
}

async fn session(api: &Api, user: Uuid) -> Value {
    let reply = api.get_as(user, DAILY).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// The kinds and minutes of a session.
fn items(session: &Value) -> Vec<(String, i64)> {
    session["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["kind"].as_str().unwrap().to_owned(),
                item["minutes"].as_i64().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn f10_r12_todays_session_uses_the_plan_minutes() {
    let api = Api::new().await;
    standard(&api).await;
    api.profile(VN, 45);
    let chosen_in_profile = busy(&api).await;
    let by_profile = session(&api, chosen_in_profile).await;

    api.profile(VN, 20);
    let user = busy(&api).await;
    let reply = save(&api, user, &json!({"sessions_per_week": 5, "minutes": 45})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let by_plan = session(&api, user).await;
    assert_eq!(
        items(&by_plan),
        items(&by_profile),
        "the shift of 45 minutes"
    );
    assert!(by_plan["minutes_planned"].as_i64().unwrap() > 20);

    let later = busy(&api).await;
    let built = session(&api, later).await;
    assert!(built["minutes_planned"].as_i64().unwrap() <= 20);
    save(&api, later, &json!({"sessions_per_week": 5, "minutes": 45})).await;
    assert_eq!(
        items(&session(&api, later).await),
        items(&built),
        "a built session keeps its minutes"
    );
    let rebuilt = api
        .post_as(later, REBUILD, &json!({}), Some(&new_key()))
        .await;
    assert_eq!(rebuilt.status, 200, "{}", rebuilt.text());
    assert!(rebuilt.json()["minutes_planned"].as_i64().unwrap() > 20);
}

#[tokio::test]
async fn f10_r12_old_profile_copies_are_asked_again_and_identity_down_still_answers() {
    let api = api().await;
    let user = learner(&api, declared(overall(5.0), overall(6.0)));
    assert_eq!(shape(&plan(&api, user).await), suggested(5, 30));

    api.identity.down(true);
    api.clock.advance(6 * 60);
    assert_eq!(
        shape(&plan(&api, user).await),
        suggested(5, 30),
        "the old copy"
    );
    let stranger = Uuid::now_v7();
    let body = plan(&api, stranger).await;
    assert_eq!(shape(&body), suggested(5, 20));
    assert_eq!(body["reasons"], json!([{"code": "NO_BANDS", "params": {}}]));
}

#[tokio::test]
async fn f10_r12_the_migration_marks_every_profile_copy_stale() {
    let db = TestDatabase::create().await.unwrap();
    let mut admin = db.admin_connection().await.unwrap();
    provision(
        &mut admin,
        &ProvisionRequest {
            database: db.name(),
            role_prefix: db.role_prefix(),
            credentials: &[ServiceCredential::development(Service::Learning)],
        },
    )
    .await
    .unwrap();
    drop(admin);
    let options = db.options_for(
        Service::Learning.account(),
        &ServiceCredential::development(Service::Learning).password,
    );
    let pool = connect_with(options, Service::Learning).await.unwrap();
    run_migrations(&pool, &shared_migrator()).await.unwrap();
    learning::migrator()
        .run_to(20_270_103_000_001, &pool)
        .await
        .unwrap();
    let user = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO learner_profiles (user_id, version, tz, locale, minutes_per_day, \
         days_per_week, stale, fetched_at) VALUES ($1, 1, 'Asia/Tokyo', 'vi', 30, 4, false, now())",
    )
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();

    run_service_migrations(&pool, &learning::migrator())
        .await
        .unwrap();
    let (stale, chosen_minutes, chosen_days, current): (bool, bool, bool, Option<f32>) =
        sqlx::query_as(
            "SELECT stale, chosen_minutes, chosen_days, current_band FROM learner_profiles \
             WHERE user_id = $1",
        )
        .bind(user)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(stale, "the copy is asked again for the bands");
    assert_eq!((chosen_minutes, chosen_days, current), (false, false, None));
}
