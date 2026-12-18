#![cfg(test)]
// Needs the local stack for the database. Run with:
// flock /tmp/learn-ielts-docker-tests.lock cargo test -p ai-media --test t4_24_night_pool -- --test-threads=2

mod support;

use std::sync::Arc;

use ai_media::night_window_cli;
use ai_media::store::night_window;
use serde_json::{Value, json};
use support::files::result_of;
use support::grammar::{
    agree, exercises_input, expected_hash, fill, item, parts_text, profiles, run_exercises,
    seed_pool, submit_as, writer,
};
use support::{Api, FnHandler, job_body, output, registry_of, saigon};

const TOPIC: &str = "GR-1-02";

fn items_of(result: &Value) -> Vec<Value> {
    result["output"]["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn many(count: usize) -> Vec<Value> {
    (0..count).map(|n| fill(&format!("pooled{n}"))).collect()
}

fn hashes_of(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| item["hash"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn f14_r14_pool_items_are_used_before_a_model_is_asked() {
    let api = Api::with_profiles(profiles()).await;
    seed_pool(&api, TOPIC, &many(8)).await;
    let (job, llm) = run_exercises(&api, exercises_input(5), Vec::new()).await;
    assert_eq!(api.state_of(job).await, "succeeded");
    assert!(llm.requests().is_empty());
    let result = result_of(&api, job).await;
    let items = items_of(&result);
    assert_eq!(items.len(), 5);
    assert!(
        items
            .iter()
            .all(|item| item["source"] == "pool" && item["ai"] == true)
    );
    let checks = &result["output"]["checks"];
    assert_eq!(
        (checks["asked"].as_i64(), checks["pool_used"].as_i64()),
        (Some(0), Some(5))
    );
    assert_eq!(checks["solved_by"], "none");
    assert_eq!(result["meta"]["calls"], 0);
}

#[tokio::test]
async fn f14_r14_only_the_shortfall_is_generated() {
    let api = Api::with_profiles(profiles()).await;
    seed_pool(&api, TOPIC, &many(3)).await;
    let fresh = vec![fill("new0"), fill("new1"), fill("new2")];
    let (job, llm) = run_exercises(
        &api,
        exercises_input(5),
        vec![writer(&fresh), agree(&fresh)],
    )
    .await;
    let result = result_of(&api, job).await;
    let items = items_of(&result);
    assert_eq!(items.len(), 5);
    let sources: Vec<&str> = items
        .iter()
        .map(|item| item["source"].as_str().unwrap())
        .collect();
    assert_eq!(sources, ["pool", "pool", "pool", "new", "new"]);
    // Two are missing; a quarter more, rounded up, is three.
    assert!(parts_text(&llm.requests()[0]).ends_with("Count: 3"));
    let checks = &result["output"]["checks"];
    assert_eq!(
        (
            checks["asked"].as_i64(),
            checks["kept"].as_i64(),
            checks["pool_used"].as_i64()
        ),
        (Some(3), Some(2), Some(3))
    );
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM grammar_exercise_pool")
            .await,
        5
    );
}

#[tokio::test]
async fn f03_r04_an_exercise_the_learner_did_is_not_repeated() {
    let api = Api::with_profiles(profiles()).await;
    let pooled = many(8);
    let hashes = seed_pool(&api, TOPIC, &pooled).await;
    let did: Vec<String> = hashes.iter().step_by(2).cloned().collect();
    let mut input = exercises_input(4);
    input["avoid"] = json!(did);
    let (job, llm) = run_exercises(&api, input, Vec::new()).await;
    assert!(llm.requests().is_empty());
    let given = hashes_of(&items_of(&result_of(&api, job).await));
    assert_eq!(given.len(), 4);
    assert!(given.iter().all(|hash| !did.contains(hash)));

    // The writer offers one of the exercises that were done: it is a duplicate, not a new item.
    let mut input = exercises_input(5);
    input["avoid"] = json!(did);
    let (job, _) = run_exercises(&api, input, vec![writer(&[pooled[0].clone()])]).await;
    let result = result_of(&api, job).await;
    assert_eq!(items_of(&result).len(), 4);
    assert_eq!(
        result["output"]["dropped"],
        json!([{"code": "DUPLICATE", "count": 1}])
    );

    // Another learner has done nothing and gets the oldest ones.
    let (job, _) = run_exercises(&api, exercises_input(4), Vec::new()).await;
    let given = hashes_of(&items_of(&result_of(&api, job).await));
    assert_eq!(given, hashes[..4].to_vec());
    assert!(given.iter().any(|hash| did.contains(hash)));
}

#[tokio::test]
async fn f14_r14_the_pool_is_filtered_by_topic_code_and_kind() {
    let api = Api::with_profiles(profiles()).await;
    seed_pool(&api, TOPIC, &[fill("a"), fill("b")]).await;
    seed_pool(&api, "GR-2-01", &[fill("other topic")]).await;
    seed_pool(
        &api,
        TOPIC,
        &[item(
            "fill_blank",
            "PRE-01",
            Some("other code ___ here."),
            &["x"],
        )],
    )
    .await;
    let mut choose = support::grammar::choose("kind");
    choose["error_code"] = json!("SVA-01");
    seed_pool(&api, TOPIC, &[choose]).await;
    let mut input = exercises_input(10);
    input["kinds"] = json!(["fill_blank"]);
    let (job, llm) = run_exercises(&api, input, vec![writer(&[])]).await;
    let result = result_of(&api, job).await;
    let items = items_of(&result);
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .all(|item| item["kind"] == "fill_blank" && item["error_code"] == "SVA-01")
    );
    assert_eq!(llm.requests().len(), 1);
}

#[tokio::test]
async fn f14_r14_the_pool_has_a_cap_per_topic() {
    let api = Api::with_profiles(profiles()).await;
    // 499 items of a kind this job does not ask for, so the pool gives none of them back.
    sqlx::query(
        "INSERT INTO grammar_exercise_pool (hash, topic_code, level, error_code, kind, content, created_at) \
         SELECT encode(sha256(g::text::bytea), 'hex'), 'GR-1-02', 1, 'ART-01', 'rewrite', '{}'::jsonb, now() \
         FROM generate_series(1, 499) AS g",
    )
    .execute(&api.db.pool)
    .await
    .unwrap();
    let mut input = exercises_input(1);
    input["kinds"] = json!(["fill_blank"]);
    let first = fill("first");
    let (job, _) = run_exercises(
        &api,
        input.clone(),
        vec![writer(std::slice::from_ref(&first)), agree(&[first])],
    )
    .await;
    assert_eq!(items_of(&result_of(&api, job).await).len(), 1);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM grammar_exercise_pool")
            .await,
        500
    );

    // The 501st is still given to the caller and is not kept. The pool serves the first one.
    input["count"] = json!(2);
    let second = fill("second");
    let (job, _) = run_exercises(
        &api,
        input,
        vec![
            writer(std::slice::from_ref(&second)),
            agree(std::slice::from_ref(&second)),
        ],
    )
    .await;
    let result = result_of(&api, job).await;
    let items = items_of(&result);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["source"], "pool");
    assert_eq!(items[1]["hash"], json!(expected_hash(&second)));
    assert_eq!(items[1]["source"], "new");
    assert_eq!(
        result["output"]["dropped"],
        json!([{"code": "POOL_FULL", "count": 1}])
    );
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM grammar_exercise_pool")
            .await,
        500
    );
}

const KIND: &str = "import.ocr";

fn night_job(api_priority: &str) -> Value {
    let mut body = job_body(KIND, None);
    body["priority"] = json!(api_priority);
    body
}

/// A queue with night jobs, and a way to ask whether a worker would take one at a moment.
struct Gate {
    api: Api,
    waiting: bool,
}

impl Gate {
    async fn new() -> Self {
        Self {
            api: Api::new().await,
            waiting: false,
        }
    }

    async fn takes(&mut self, at: time::OffsetDateTime) -> bool {
        if !self.waiting {
            let reply = self.api.create("content", &night_job("night")).await;
            assert_eq!(reply.status, 202, "{}", reply.text());
            // The test moves the clock back and forth: the job is due at any moment.
            sqlx::query("UPDATE jobs SET run_after = '2000-01-01T00:00:00Z'")
                .execute(&self.api.db.pool)
                .await
                .unwrap();
            self.waiting = true;
        }
        self.api.clock.set(at);
        let worker = self.api.worker(registry_of(
            KIND,
            FnHandler::of(|_| async { Ok(output("ok")) }),
        ));
        let ran = worker.run_once().await.unwrap();
        if ran {
            self.waiting = false;
        }
        ran
    }
}

#[tokio::test]
async fn f14_r04_a_night_job_waits_outside_the_window() {
    let api = Api::new().await;
    api.clock.set(saigon(12, 0, 0));
    let night = api.create_ok_with(&night_job("night")).await;
    let minutes = api.create_ok_with(&night_job("minutes")).await;
    let worker = api.worker(registry_of(
        KIND,
        FnHandler::of(|_| async { Ok(output("ok")) }),
    ));
    assert_eq!(api.drain(&worker).await, 1);
    assert_eq!(api.state_of(minutes).await, "succeeded");
    assert_eq!(api.state_of(night).await, "queued");
    api.clock.set(saigon(26, 30, 0));
    assert_eq!(api.drain(&worker).await, 1);
    assert_eq!(api.state_of(night).await, "succeeded");
}

#[tokio::test]
async fn f14_r04_the_window_edges_and_midnight() {
    let mut gate = Gate::new().await;
    // The default window is 01:00 to 05:00 in Ho Chi Minh City; the end is not inside.
    assert!(!gate.takes(saigon(0, 59, 0)).await);
    assert!(gate.takes(saigon(1, 0, 0)).await);
    assert!(gate.takes(saigon(4, 59, 0)).await);
    assert!(!gate.takes(saigon(5, 0, 0)).await);

    // A window over midnight.
    let pool = gate.api.db.pool.clone();
    night_window::set_hours(&pool, 22 * 60, 3 * 60, None, "test", gate.api.now())
        .await
        .unwrap();
    assert!(gate.takes(saigon(23, 30, 0)).await);
    assert!(gate.takes(saigon(2, 0, 0)).await);
    assert!(!gate.takes(saigon(12, 0, 0)).await);
    assert!(!gate.takes(saigon(3, 0, 0)).await);

    // The same start and end is an empty window.
    night_window::set_hours(&pool, 60, 60, None, "test", gate.api.now())
        .await
        .unwrap();
    for hour in [0, 1, 2, 12, 23] {
        assert!(!gate.takes(saigon(hour, 0, 0)).await, "{hour}");
    }

    // Another zone moves the window: 02:00 in New York is 14:00 in Ho Chi Minh City.
    night_window::set_hours(
        &pool,
        60,
        300,
        Some("America/New_York"),
        "test",
        gate.api.now(),
    )
    .await
    .unwrap();
    assert!(!gate.takes(saigon(2, 30, 0)).await);
    assert!(gate.takes(saigon(14, 0, 0)).await);
}

#[tokio::test]
async fn f14_r04_a_disabled_window_holds_night_jobs() {
    let mut gate = Gate::new().await;
    let pool = gate.api.db.pool.clone();
    night_window::set_enabled(&pool, false, "test", gate.api.now())
        .await
        .unwrap();
    for hour in [2, 3, 12] {
        assert!(!gate.takes(saigon(hour, 30, 0)).await, "{hour}");
    }
    night_window::set_enabled(&pool, true, "test", gate.api.now())
        .await
        .unwrap();
    assert!(gate.takes(saigon(2, 30, 0)).await);
}

async fn run_command(api: &Api, args: &[&str]) -> (u8, String, String) {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = night_window_cli::run_on(&api.db.pool, &args, &mut out, &mut err).await;
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[tokio::test]
async fn f14_r04_the_command_changes_the_window_and_refuses_bad_values() {
    let api = Api::new().await;
    let (code, out, _) = run_command(&api, &["show"]).await;
    assert_eq!(code, 0);
    assert!(
        out.starts_with("01:00 - 05:00  Asia/Ho_Chi_Minh  enabled"),
        "{out}"
    );
    let (code, out, _) = run_command(
        &api,
        &[
            "set",
            "--start",
            "02:00",
            "--end",
            "06:00",
            "--tz",
            "Asia/Ho_Chi_Minh",
            "--actor",
            "x",
        ],
    )
    .await;
    assert_eq!(code, 0, "{out}");
    let window = night_window::get(&api.db.pool).await.unwrap();
    assert_eq!(
        (
            window.start_minute,
            window.end_minute,
            window.tz.as_str(),
            window.updated_by.as_deref()
        ),
        (120, 360, "Asia/Ho_Chi_Minh", Some("x"))
    );
    let (_, shown, _) = run_command(&api, &["show"]).await;
    assert!(shown.starts_with("02:00 - 06:00"), "{shown}");

    for args in [
        vec![
            "set",
            "--start",
            "02:00",
            "--end",
            "06:00",
            "--tz",
            "Mars/Base",
            "--actor",
            "x",
        ],
        vec!["set", "--start", "25:00", "--end", "06:00", "--actor", "x"],
        vec!["set", "--start", "02:60", "--end", "06:00", "--actor", "x"],
        vec!["set", "--start", "2:00", "--end", "06:00", "--actor", "x"],
        vec!["set", "--start", "03:00", "--end", "07:00"],
        vec!["set", "--start", "03:00", "--actor", "x"],
        vec!["set", "--start", "03:00", "--end", "07:00", "--actor", ""],
        vec!["enable"],
        vec!["bogus"],
    ] {
        let (code, _, err) = run_command(&api, &args).await;
        assert_ne!(code, 0, "{args:?}");
        assert!(!err.is_empty());
        let after = night_window::get(&api.db.pool).await.unwrap();
        assert_eq!(after, window, "{args:?}");
    }

    let (code, out, _) = run_command(&api, &["disable", "--actor", "y"]).await;
    assert_eq!(code, 0);
    assert!(
        out.contains("disabled") && out.contains("changed by y"),
        "{out}"
    );
    let (code, out, _) = run_command(&api, &["enable", "--actor", "y"]).await;
    assert_eq!(code, 0);
    assert!(out.contains("enabled"), "{out}");

    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = night_window_cli::run(&["show".to_owned()], &|_| None, &mut out, &mut err).await;
    assert_eq!(code, night_window_cli::EXIT_NO_DATABASE);
}

#[tokio::test]
async fn f14_r04_a_job_running_when_the_window_closes_finishes() {
    let api = Api::new().await;
    api.clock.set(saigon(4, 59, 59));
    let night = api.create_ok_with(&night_job("night")).await;
    let clock = api.clock.clone();
    let worker = api.worker(registry_of(
        KIND,
        FnHandler::of(move |_| {
            let clock = Arc::clone(&clock);
            async move {
                clock.advance(82);
                Ok(output("late"))
            }
        }),
    ));
    assert!(worker.run_once().await.unwrap());
    assert_eq!(api.state_of(night).await, "succeeded");
    // The window is closed now, so a second night job waits.
    api.create_ok_with(&night_job("night")).await;
    assert!(!worker.run_once().await.unwrap());
}

#[tokio::test]
async fn f14_r04_night_jobs_of_the_grammar_kind_obey_the_window() {
    let api = Api::with_profiles(profiles()).await;
    api.clock.set(saigon(12, 0, 0));
    let good = fill("one");
    let job = submit_as(
        &api,
        "grammar.exercises",
        "night",
        "grammar_request",
        None,
        exercises_input(1),
    )
    .await;
    let llm = support::grammar::scripted(vec![writer(std::slice::from_ref(&good)), agree(&[good])]);
    let worker = api.worker(support::grammar::registry(llm.clone()));
    assert_eq!(api.drain(&worker).await, 0);
    assert_eq!(api.state_of(job).await, "queued");
    api.clock.set(saigon(27, 0, 0));
    assert_eq!(api.drain(&worker).await, 1);
    assert_eq!(items_of(&result_of(&api, job).await).len(), 1);
}
