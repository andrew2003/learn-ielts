#![cfg(test)]

mod support;

use serde_json::{Value, json};
use support::{Caller, Harness, Reply, get, patch, put};
use uuid::Uuid;

const PROFILE: &str = "/api/v1/me/profile";
const SETTINGS: &str = "/api/v1/me/settings";
const EVENT: &str = "identity.profile.updated.v1";

async fn put_profile(harness: &Harness, caller: Caller, body: &Value) -> Reply {
    harness
        .send(harness.as_user(put(PROFILE).fresh_key().json(body), caller))
        .await
}

async fn put_profile_if(harness: &Harness, caller: Caller, etag: &str, body: &Value) -> Reply {
    harness
        .send(harness.as_user(
            put(PROFILE).fresh_key().header("If-Match", etag).json(body),
            caller,
        ))
        .await
}

async fn get_profile(harness: &Harness, caller: Caller) -> Reply {
    harness.send(harness.as_user(get(PROFILE), caller)).await
}

async fn patch_settings(harness: &Harness, caller: Caller, body: &Value) -> Reply {
    harness
        .send(harness.as_user(patch(SETTINGS).fresh_key().json(body), caller))
        .await
}

async fn get_settings(harness: &Harness, caller: Caller) -> Reply {
    harness.send(harness.as_user(get(SETTINGS), caller)).await
}

async fn learner(harness: &Harness, email: &str) -> Caller {
    harness.sign_in(email).await.caller
}

fn fields_of(reply: &Reply) -> Vec<(String, String)> {
    reply.json()["errors"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    (
                        item["field"].as_str().unwrap().to_owned(),
                        item["code"].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn full_profile() -> Value {
    json!({
        "current_band": {"overall": 5.5, "listening": 6},
        "target_band": {"overall": 7},
        "exam_date": "2027-03-20",
        "weakest_skill": "listening",
        "minutes_per_day": 30,
        "days_per_week": 4,
        "onboarding_done": true,
    })
}

#[tokio::test]
async fn f10_r01_a_new_learner_has_defaults_and_they_are_named() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "new@example.test").await;
    let reply = get_profile(&harness, caller).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("etag").unwrap(), "\"0\"");
    let body = reply.json();
    assert_eq!(body["minutes_per_day"], 20);
    assert_eq!(body["days_per_week"], 5);
    assert_eq!(
        body["defaults_used"],
        json!(["days_per_week", "minutes_per_day"])
    );
    assert_eq!(body["onboarding_done"], false);
    assert_eq!(body["exam_date"], Value::Null);
    assert_eq!(body["weakest_skill"], Value::Null);
    for set in ["current_band", "target_band"] {
        assert_eq!(
            body[set],
            json!({"overall": null, "listening": null, "reading": null, "writing": null, "speaking": null})
        );
    }
}

#[tokio::test]
async fn f10_r01_every_answer_can_be_skipped() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "skip@example.test").await;
    let empty = put_profile(&harness, caller, &json!({})).await;
    assert_eq!(empty.status, 200, "{}", empty.text());
    let done = put_profile(&harness, caller, &json!({"onboarding_done": true})).await;
    assert_eq!(done.status, 200);
    let body = get_profile(&harness, caller).await.json();
    assert_eq!(body["onboarding_done"], true);
    assert_eq!(body["minutes_per_day"], 20);
    assert_eq!(body["exam_date"], Value::Null);
    let nulls = put_profile(
        &harness,
        caller,
        &json!({"current_band": null, "exam_date": null, "minutes_per_day": null, "onboarding_done": true}),
    )
    .await;
    assert_eq!(nulls.status, 200);
}

#[tokio::test]
async fn f10_r01_saved_answers_come_back_and_leave_defaults_used() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "saved@example.test").await;
    let saved = put_profile(&harness, caller, &full_profile()).await;
    assert_eq!(saved.status, 200, "{}", saved.text());
    assert_eq!(saved.header("etag").unwrap(), "\"1\"");
    let body = get_profile(&harness, caller).await.json();
    assert_eq!(body["current_band"]["overall"], 5.5);
    assert_eq!(body["current_band"]["listening"], 6);
    assert_eq!(body["current_band"]["reading"], Value::Null);
    assert_eq!(body["target_band"]["overall"], 7);
    assert_eq!(body["exam_date"], "2027-03-20");
    assert_eq!(body["weakest_skill"], "listening");
    assert_eq!(body["minutes_per_day"], 30);
    assert_eq!(body["days_per_week"], 4);
    assert_eq!(body["defaults_used"], json!([]));
    assert_eq!(saved.json(), body);
}

#[tokio::test]
async fn f10_r01_put_replaces_the_profile() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "replace@example.test").await;
    put_profile(&harness, caller, &full_profile()).await;
    let replaced = put_profile(&harness, caller, &json!({"minutes_per_day": 45})).await;
    assert_eq!(replaced.status, 200);
    let body = get_profile(&harness, caller).await.json();
    assert_eq!(body["exam_date"], Value::Null);
    assert_eq!(body["minutes_per_day"], 45);
    assert_eq!(body["days_per_week"], 5);
    assert_eq!(body["defaults_used"], json!(["days_per_week"]));
    assert_eq!(body["current_band"]["overall"], Value::Null);
    assert_eq!(body["onboarding_done"], false);
}

#[tokio::test]
async fn f10_r04_bad_values_are_422_with_every_field_named() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "bad@example.test").await;
    let cases = [
        (
            json!({"current_band": {"overall": 6.3}}),
            "current_band.overall",
        ),
        (
            json!({"target_band": {"writing": 9.5}}),
            "target_band.writing",
        ),
        (
            json!({"current_band": {"reading": -1}}),
            "current_band.reading",
        ),
        (
            json!({"current_band": {"speaking": "6"}}),
            "current_band.speaking",
        ),
        (json!({"minutes_per_day": 4}), "minutes_per_day"),
        (json!({"minutes_per_day": 241}), "minutes_per_day"),
        (json!({"days_per_week": 0}), "days_per_week"),
        (json!({"days_per_week": 8}), "days_per_week"),
        (json!({"exam_date": "2026-02-30"}), "exam_date"),
        (json!({"exam_date": "soon"}), "exam_date"),
        (json!({"exam_date": "2101-01-01"}), "exam_date"),
        (json!({"weakest_skill": "grammar"}), "weakest_skill"),
        (json!({"user_id": Uuid::now_v7()}), "user_id"),
        (json!({"current_band": {"extra": 5}}), "current_band.extra"),
    ];
    for (body, field) in cases {
        let reply = put_profile(&harness, caller, &body).await;
        assert_eq!(reply.status, 422, "{body}");
        assert!(
            fields_of(&reply).iter().any(|(name, _)| name == field),
            "{body}: {:?}",
            fields_of(&reply)
        );
    }
    let both = put_profile(
        &harness,
        caller,
        &json!({"minutes_per_day": 1, "exam_date": "nope"}),
    )
    .await;
    assert_eq!(both.status, 422);
    let names: Vec<String> = fields_of(&both).into_iter().map(|(name, _)| name).collect();
    assert!(names.contains(&"minutes_per_day".to_owned()));
    assert!(names.contains(&"exam_date".to_owned()));
    assert_eq!(harness.count("SELECT count(*) FROM user_profiles").await, 0);
}

#[tokio::test]
async fn f10_r04_no_change_means_no_event_and_no_new_version() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "same@example.test").await;
    let first = put_profile(&harness, caller, &full_profile()).await;
    let second = put_profile(&harness, caller, &full_profile()).await;
    assert_eq!(second.status, 200);
    assert_eq!(first.header("etag"), second.header("etag"));
    assert_eq!(harness.events_named(EVENT).await.len(), 1);
}

#[tokio::test]
async fn f10_r04_a_change_emits_one_event_with_names_only() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "event@example.test").await;
    let body = json!({
        "current_band": {"overall": 5.5},
        "exam_date": "2027-03-20",
        "minutes_per_day": 30,
    });
    let reply = put_profile(&harness, caller, &body).await;
    assert_eq!(reply.status, 200);
    let events = harness.events_named(EVENT).await;
    assert_eq!(events.len(), 1);
    let payload = &events[0];
    let mut keys: Vec<&String> = payload.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["changed_fields", "user_id", "version"]);
    assert_eq!(
        payload["changed_fields"],
        json!([
            "profile.current_band",
            "profile.exam_date",
            "profile.minutes_per_day"
        ])
    );
    let text = payload.to_string();
    assert!(!text.contains("5.5") && !text.contains("2027"), "{text}");
    assert_eq!(payload["user_id"], caller.user_id.to_string());
    assert_eq!(payload["version"], 2, "users 1 + profile 1");
}

#[tokio::test]
async fn f10_r04_a_failure_after_the_event_leaves_nothing() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "atomic@example.test").await;
    let events_before = harness.event_subjects().await.len();
    let mut admin = harness.db.admin_connection().await.unwrap();
    sqlx::query(
        "CREATE FUNCTION identity.fail_event() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'forced'; END $$",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER fail_event BEFORE INSERT ON identity.outbox_events \
         FOR EACH ROW EXECUTE FUNCTION identity.fail_event()",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let reply = put_profile(&harness, caller, &full_profile()).await;
    assert_eq!(reply.status, 500);
    assert_eq!(harness.count("SELECT count(*) FROM user_profiles").await, 0);
    assert_eq!(harness.event_subjects().await.len(), events_before);
    let settings = patch_settings(&harness, caller, &json!({"font_scale": 115})).await;
    assert_eq!(settings.status, 500);
    assert_eq!(harness.count("SELECT count(*) FROM user_settings").await, 0);
}

#[tokio::test]
async fn f10_r04_a_stale_if_match_is_412_and_changes_nothing() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "stale@example.test").await;
    let first = put_profile_if(&harness, caller, "\"0\"", &json!({"minutes_per_day": 30})).await;
    assert_eq!(first.status, 200);
    let etag = first.header("etag").unwrap();
    let second = put_profile(&harness, caller, &json!({"minutes_per_day": 40})).await;
    assert_eq!(second.status, 200);
    let stale = put_profile_if(&harness, caller, &etag, &json!({"minutes_per_day": 50})).await;
    assert_eq!(stale.status, 412);
    assert_eq!(stale.code(), "PRECONDITION_FAILED");
    assert_eq!(
        get_profile(&harness, caller).await.json()["minutes_per_day"],
        40
    );
    let fresh = second.header("etag").unwrap();
    let right = put_profile_if(&harness, caller, &fresh, &json!({"minutes_per_day": 50})).await;
    assert_eq!(right.status, 200);
}

#[tokio::test]
async fn f10_r01_two_saves_with_the_same_if_match_one_wins() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "race@example.test").await;
    let (first, second) = (
        json!({"minutes_per_day": 30}),
        json!({"minutes_per_day": 60}),
    );
    let (a, b) = tokio::join!(
        put_profile_if(&harness, caller, "\"0\"", &first),
        put_profile_if(&harness, caller, "\"0\"", &second),
    );
    let mut statuses = [a.status, b.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 412]);
    assert_eq!(harness.events_named(EVENT).await.len(), 1);
}

#[tokio::test]
async fn f10_r01_the_same_idempotency_key_replays_the_answer() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "key@example.test").await;
    let key = Uuid::now_v7();
    let send =
        |body: Value| harness.send(harness.as_user(put(PROFILE).key(key).json(&body), caller));
    let first = send(json!({"minutes_per_day": 30})).await;
    let again = send(json!({"minutes_per_day": 30})).await;
    assert_eq!(first.status, 200);
    assert_eq!(again.status, 200);
    assert_eq!(first.json(), again.json());
    assert_eq!(harness.events_named(EVENT).await.len(), 1);
    let other = send(json!({"minutes_per_day": 31})).await;
    assert_eq!(other.code(), "IDEMPOTENCY_MISMATCH");
    let missing = harness
        .send(harness.as_user(put(PROFILE).json(&json!({})), caller))
        .await;
    assert_eq!(missing.status, 400);
}

#[tokio::test]
async fn f10_r08_settings_default_and_partial_update() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "settings@example.test").await;
    let reply = get_settings(&harness, caller).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("etag").unwrap(), "\"0\"");
    assert_eq!(
        reply.json(),
        json!({
            "explain_lang": "vi", "reminder_time": null, "theme": "system", "font_scale": 100,
            "shortcuts": true, "diagnose_limit": 5, "transcript_after_replays": 2,
            "dictation_level": "auto", "voice_id": null,
        })
    );
    let changed = patch_settings(&harness, caller, &json!({"font_scale": 115})).await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    assert_eq!(changed.header("etag").unwrap(), "\"1\"");
    let body = get_settings(&harness, caller).await.json();
    assert_eq!(body["font_scale"], 115);
    assert_eq!(body["theme"], "system");
    assert_eq!(body["diagnose_limit"], 5);
    let events = harness.events_named(EVENT).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["changed_fields"], json!(["settings.font_scale"]));
    let same = patch_settings(&harness, caller, &json!({"font_scale": 115})).await;
    assert_eq!(same.status, 200);
    assert_eq!(harness.events_named(EVENT).await.len(), 1);
}

#[tokio::test]
async fn f10_r08_settings_validation() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "settings-bad@example.test").await;
    let bad = [
        (json!({}), "body"),
        (json!({"font_scale": 105}), "font_scale"),
        (json!({"reminder_time": "24:00"}), "reminder_time"),
        (json!({"theme": "blue"}), "theme"),
        (json!({"diagnose_limit": 41}), "diagnose_limit"),
        (json!({"explain_lang": "fr"}), "explain_lang"),
        (json!({"theme": null}), "theme"),
        (json!({"voice_id": "x"}), "voice_id"),
        (json!({"shortcuts": null}), "shortcuts"),
        (
            json!({"transcript_after_replays": 6}),
            "transcript_after_replays",
        ),
        (json!({"dictation_level": "all"}), "dictation_level"),
        (json!({"unknown": 1}), "unknown"),
    ];
    for (body, field) in bad {
        let reply = patch_settings(&harness, caller, &body).await;
        assert_eq!(reply.status, 422, "{body}");
        assert!(
            fields_of(&reply).iter().any(|(name, _)| name == field),
            "{body}"
        );
    }
    let set = patch_settings(&harness, caller, &json!({"reminder_time": "07:30"})).await;
    assert_eq!(set.json()["reminder_time"], "07:30");
    let cleared = patch_settings(&harness, caller, &json!({"reminder_time": null})).await;
    assert_eq!(cleared.status, 200);
    assert_eq!(cleared.json()["reminder_time"], Value::Null);
    let voice = Uuid::now_v7();
    let with_voice = patch_settings(&harness, caller, &json!({"voice_id": voice})).await;
    assert_eq!(with_voice.json()["voice_id"], voice.to_string());
}

#[tokio::test]
async fn f10_r03_settings_follow_the_account_across_devices() {
    let harness = Harness::new().await;
    let email = "devices@example.test";
    let device_a = harness.sign_in_device(email, "Laptop").await.caller;
    let device_b = harness.sign_in_device(email, "Phone").await.caller;
    assert_eq!(device_a.user_id, device_b.user_id);
    assert_ne!(device_a.device_id, device_b.device_id);
    let before = get_settings(&harness, device_b).await;
    let old_etag = before.header("etag").unwrap();
    patch_settings(&harness, device_a, &json!({"theme": "dark"})).await;
    let seen = get_settings(&harness, device_b).await;
    assert_eq!(seen.json()["theme"], "dark");
    assert_ne!(seen.header("etag").unwrap(), old_etag);
    let stale = harness
        .send(
            harness.as_user(
                patch(SETTINGS)
                    .fresh_key()
                    .header("If-Match", &old_etag)
                    .json(&json!({"theme": "light"})),
                device_b,
            ),
        )
        .await;
    assert_eq!(stale.status, 412);
    assert_eq!(
        get_settings(&harness, device_a).await.json()["theme"],
        "dark"
    );
}

#[tokio::test]
async fn f10_r11_one_learner_never_sees_another() {
    let harness = Harness::new().await;
    let a = learner(&harness, "a@example.test").await;
    let b = learner(&harness, "b@example.test").await;
    put_profile(&harness, a, &json!({"minutes_per_day": 30})).await;
    put_profile(&harness, b, &json!({"minutes_per_day": 90})).await;
    patch_settings(&harness, a, &json!({"theme": "dark"})).await;
    patch_settings(&harness, b, &json!({"theme": "light"})).await;
    assert_eq!(get_profile(&harness, a).await.json()["minutes_per_day"], 30);
    assert_eq!(get_profile(&harness, b).await.json()["minutes_per_day"], 90);
    assert_eq!(get_settings(&harness, a).await.json()["theme"], "dark");
    assert_eq!(get_settings(&harness, b).await.json()["theme"], "light");
    let forged = put_profile(&harness, a, &json!({"user_id": b.user_id})).await;
    assert_eq!(forged.status, 422);
    let forged = patch_settings(&harness, a, &json!({"user_id": b.user_id})).await;
    assert_eq!(forged.status, 422);
    assert_eq!(get_profile(&harness, b).await.json()["minutes_per_day"], 90);
}

#[tokio::test]
async fn f10_r01_the_internal_profile_has_everything_and_needs_the_service_token() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "internal@example.test").await;
    put_profile(&harness, caller, &full_profile()).await;
    patch_settings(&harness, caller, &json!({"theme": "dark"})).await;
    let path = format!("/internal/v1/users/{}/profile", caller.user_id);
    let reply = harness.send(harness.as_service(get(&path))).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let body = reply.json();
    assert_eq!(body["user_id"], caller.user_id.to_string());
    assert_eq!(body["version"], 3, "users 1 + profile 1 + settings 1");
    assert_eq!(body["profile"]["minutes_per_day"], 30);
    assert_eq!(body["settings"]["theme"], "dark");
    assert!(body["tz"].is_string() && body["locale"].is_string());

    let none = harness.send(get(&path)).await;
    assert_eq!(none.status, 401);
    let as_learner = harness.send(harness.as_user(get(&path), caller)).await;
    assert_eq!(as_learner.status, 401);

    let unknown = format!("/internal/v1/users/{}/profile", Uuid::now_v7());
    assert_eq!(
        harness.send(harness.as_service(get(&unknown))).await.status,
        404
    );
    let malformed = harness
        .send(harness.as_service(get("/internal/v1/users/nope/profile")))
        .await;
    assert_eq!(malformed.status, 404);

    let staff = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, account_type, email, locale, created_at, updated_at) \
         VALUES ($1, 'staff', 'staff@example.test', 'en', now(), now())",
    )
    .bind(staff)
    .execute(&harness.pool)
    .await
    .unwrap();
    let staff_path = format!("/internal/v1/users/{staff}/profile");
    assert_eq!(
        harness
            .send(harness.as_service(get(&staff_path)))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn f10_r04_update_me_event_version_follows_the_sum() {
    let harness = Harness::new().await;
    let caller = learner(&harness, "sum@example.test").await;
    put_profile(&harness, caller, &json!({"minutes_per_day": 30})).await;
    put_profile(&harness, caller, &json!({"minutes_per_day": 40})).await;
    patch_settings(&harness, caller, &json!({"theme": "dark"})).await;
    let renamed = harness
        .send(
            harness.as_user(
                patch("/api/v1/me")
                    .fresh_key()
                    .json(&json!({"display_name": "Mai"})),
                caller,
            ),
        )
        .await;
    assert_eq!(renamed.status, 200, "{}", renamed.text());
    let events = harness.events_named(EVENT).await;
    let last = events.last().unwrap();
    assert_eq!(last["changed_fields"], json!(["display_name"]));
    assert_eq!(
        last["version"],
        2 + 2 + 1,
        "users 2 + profile 2 + settings 1"
    );
    let versions: Vec<i64> = events
        .iter()
        .map(|e| e["version"].as_i64().unwrap())
        .collect();
    assert!(
        versions.windows(2).all(|pair| pair[0] < pair[1]),
        "{versions:?}"
    );
}
