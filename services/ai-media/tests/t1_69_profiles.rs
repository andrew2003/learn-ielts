#![cfg(test)]

mod support;

use std::sync::{Arc, Mutex};

use ai_media::domain::codes::{JobCode, JobError};
use ai_media::domain::output::{JobMeta, JobOutput};
use ai_media::domain::profile::Profiles;
use ai_media::profile_cli;
use ai_media::store::profiles::{self, Change};
use serde_json::json;
use support::{Api, FnHandler, registry_of};
use uuid::Uuid;

const TASK: &str = "import.ocr";
const LEAK: &str = "sk-ant-LEAK";
const DB_PASSWORD: &str = "ai_media_dev";

async fn cli(api: &Api, args: &[&str]) -> (u8, String, String) {
    cli_env(api, args, &|_| None).await
}

async fn cli_env(
    api: &Api,
    args: &[&str],
    env: &dyn Fn(&str) -> Option<String>,
) -> (u8, String, String) {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = profile_cli::run_on(&api.db.pool, &args, env, &mut out, &mut err).await;
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

async fn ok(api: &Api, args: &[&str]) -> String {
    let (code, out, err) = cli(api, args).await;
    assert_eq!(code, 0, "{args:?}: {err}");
    out
}

#[tokio::test]
async fn f14_r02_set_adds_a_version_and_moves_the_pointer() {
    let api = Api::new().await;
    ok(
        &api,
        &[
            "set",
            TASK,
            "--model",
            "model-two",
            "--reason",
            "try it",
            "--actor",
            "owner",
        ],
    )
    .await;
    let list = ok(&api, &["list"]).await;
    assert!(
        list.lines().any(|line| line.starts_with(TASK)
            && line.contains("v2")
            && line.contains("model-two")),
        "{list}"
    );
    let show = ok(&api, &["show", TASK]).await;
    assert!(show.contains("v1") && show.contains("v2"), "{show}");
    assert!(
        show.lines()
            .any(|line| line.starts_with('*') && line.contains("v2")),
        "{show}"
    );
    let log = profiles::log(&api.db.pool, Some(TASK), 20).await.unwrap();
    let sets: Vec<_> = log.iter().filter(|line| line.action == "set").collect();
    assert_eq!(sets.len(), 1);
    assert_eq!(
        (sets[0].actor.as_str(), sets[0].reason.as_deref()),
        ("owner", Some("try it"))
    );
    assert_eq!((sets[0].from_version, sets[0].to_version), (Some(1), 2));
    let text = ok(&api, &["log", TASK]).await;
    assert!(text.contains("set") && text.contains("owner"), "{text}");
}

fn recorder(
    seen: Arc<Mutex<Vec<(Uuid, u32, String)>>>,
    flaky: Option<Uuid>,
) -> ai_media::worker::Registry {
    registry_of(
        "import.detect_tests",
        FnHandler::of(move |context| {
            let seen = seen.clone();
            async move {
                let profile = context.profile.clone().unwrap();
                seen.lock()
                    .unwrap()
                    .push((context.id, context.attempt, profile.model.clone()));
                if Some(context.id) == flaky && context.attempt == 1 {
                    return Err(JobError::retryable(JobCode::ProviderUnavailable));
                }
                Ok(JobOutput {
                    schema: "test@1".to_owned(),
                    meta: JobMeta::new("fake", &profile.model, Some(1), "fake", 1),
                    output: Some(json!({})),
                    warnings: Vec::new(),
                })
            }
        }),
    )
}

#[tokio::test]
async fn f14_r02_job_accepted_before_the_change_keeps_its_profile() {
    let api = Api::new().await;
    let kind = "import.detect_tests";
    let first = api.create_ok(kind, None).await;
    ok(&api, &["set", kind, "--model", "model-two"]).await;
    let second = api.create_ok(kind, None).await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let worker = api.worker(recorder(seen.clone(), Some(first)));
    assert_eq!(api.drain(&worker).await, 3);
    let models = |id: Uuid| -> Vec<(u32, String)> {
        seen.lock()
            .unwrap()
            .iter()
            .filter(|row| row.0 == id)
            .map(|row| (row.1, row.2.clone()))
            .collect()
    };
    assert_eq!(
        models(first),
        vec![(1, "fake-llm".to_owned()), (2, "fake-llm".to_owned())]
    );
    assert_eq!(models(second), vec![(1, "model-two".to_owned())]);
    assert_eq!(api.column_i32(first, "profile_version").await, 1);
    assert_eq!(api.column_i32(second, "profile_version").await, 2);
    let old = api.result("content", first).await.json();
    assert_eq!(old["meta"]["model"], "fake-llm");
    let new = api.result("content", second).await.json();
    assert_eq!(new["meta"]["model"], "model-two");
}

#[tokio::test]
async fn f14_r12_rollback_returns_to_the_previous_version_and_keeps_history() {
    let api = Api::new().await;
    let (code, _, err) = cli(&api, &["rollback", TASK]).await;
    assert_eq!(code, 1, "nothing before v1");
    assert!(err.contains("nothing to go back to"), "{err}");
    ok(&api, &["set", TASK, "--model", "model-two"]).await;
    ok(&api, &["rollback", TASK, "--reason", "worse"]).await;
    let list = ok(&api, &["list"]).await;
    assert!(
        list.lines()
            .any(|line| line.starts_with(TASK) && line.contains("v1")),
        "{list}"
    );
    let history = profiles::history(&api.db.pool, TASK).await.unwrap();
    assert_eq!(history.len(), 2, "no version is deleted");
    let actions: Vec<_> = profiles::log(&api.db.pool, Some(TASK), 20)
        .await
        .unwrap()
        .into_iter()
        .rev()
        .map(|line| line.action)
        .collect();
    assert_eq!(actions, ["seed", "set", "rollback"]);
    let (code, _, err) = cli(&api, &["rollback", TASK]).await;
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("nothing to go back to"), "{err}");
    ok(&api, &["rollback", TASK, "--to", "2"]).await;
    let (code, _, _) = cli(&api, &["rollback", TASK, "--to", "2"]).await;
    assert_eq!(code, 1, "already active");
    let (code, _, _) = cli(&api, &["rollback", TASK, "--to", "9"]).await;
    assert_eq!(code, 1, "no such version");
}

#[tokio::test]
async fn f14_r12_rollback_walks_back_through_several_sets() {
    let api = Api::new().await;
    ok(&api, &["set", TASK, "--model", "m2"]).await;
    ok(&api, &["set", TASK, "--model", "m3"]).await;
    ok(&api, &["rollback", TASK]).await;
    assert_eq!(
        profiles::active(&api.db.pool, TASK)
            .await
            .unwrap()
            .unwrap()
            .model,
        "m2"
    );
    ok(&api, &["rollback", TASK]).await;
    assert_eq!(
        profiles::active(&api.db.pool, TASK)
            .await
            .unwrap()
            .unwrap()
            .model,
        "fake-llm"
    );
}

#[tokio::test]
async fn f14_r02_set_with_same_values_creates_nothing() {
    let api = Api::new().await;
    let (code, _, err) = cli(
        &api,
        &["set", TASK, "--model", "fake-llm", "--provider", "fake"],
    )
    .await;
    assert_eq!(code, 1);
    assert!(err.contains("nothing changes"), "{err}");
    let (code, _, _) = cli(&api, &["set", TASK]).await;
    assert_eq!(code, 1);
    assert_eq!(
        profiles::history(&api.db.pool, TASK).await.unwrap().len(),
        1
    );
}

#[tokio::test]
async fn f14_r02_bad_values_are_refused_without_echoing_them() {
    let api = Api::new().await;
    let secret = "sk-ant-SECRET";
    let long = "x".repeat(201);
    let cases: Vec<(Vec<&str>, u8)> = vec![
        (vec!["set", TASK, "--provider", secret], 1),
        (vec!["set", TASK, "--model", "a b"], 1),
        (
            vec!["set", TASK, "--model", secret, "--prompt-version", "99"],
            1,
        ),
        (vec!["set", TASK, "--prompt-version", "99"], 1),
        (vec!["set", TASK, "--prompt-version", secret], 2),
        (vec!["set", TASK, "--param", "api_key=sk-ant-SECRET"], 1),
        (vec!["set", TASK, "--param", "token=sk-ant-SECRET"], 1),
        (vec!["set", TASK, "--param", "Bad-Name=1"], 1),
        (vec!["set", TASK, "--mode", secret], 1),
        (vec!["set", TASK, "--reason", &long], 1),
        (vec!["set", TASK, "--actor", "a\nb", "--model", "m"], 1),
        (vec!["set", TASK, "--sk-ant-SECRET", "x"], 2),
        (vec!["set", TASK, "--model"], 2),
        (vec!["set", TASK, "--param", secret], 2),
        (vec!["set", "import.page_split", "--model", "x"], 1),
        (vec!["set", secret, "--model", "x"], 1),
        (vec!["show", secret], 1),
        (vec!["rollback", secret], 1),
        (vec![secret], 2),
        (vec![], 2),
    ];
    for (args, expected) in cases {
        let (code, out, err) = cli(&api, &args).await;
        assert_eq!(code, expected, "{args:?}: {err}");
        assert!(!out.contains(secret) && !err.contains(secret), "{args:?}");
    }
    assert_eq!(
        profiles::history(&api.db.pool, TASK).await.unwrap().len(),
        1
    );
}

#[tokio::test]
async fn f14_r02_params_can_be_set_and_removed() {
    let api = Api::new().await;
    ok(
        &api,
        &[
            "set",
            TASK,
            "--param",
            "temperature=0.2",
            "--param",
            "style=plain",
        ],
    )
    .await;
    let active = profiles::active(&api.db.pool, TASK).await.unwrap().unwrap();
    assert_eq!(active.params["temperature"], json!(0.2));
    assert_eq!(active.params["style"], json!("plain"));
    ok(&api, &["set", TASK, "--param", "style="]).await;
    let active = profiles::active(&api.db.pool, TASK).await.unwrap().unwrap();
    assert!(!active.params.contains_key("style"));
}

#[tokio::test]
async fn f14_r02_no_key_is_ever_printed() {
    let url = "postgres://ai_media:ai_media_dev@127.0.0.1:1/none";
    let api = Api::new().await;
    let env = |name: &str| match name {
        "ANTHROPIC_API_KEY" => Some(LEAK.to_owned()),
        "DATABASE_URL" => Some(url.to_owned()),
        "USER" => Some("tester".to_owned()),
        _ => None,
    };
    let runs: Vec<Vec<&str>> = vec![
        vec!["list"],
        vec!["show", TASK],
        vec!["set", TASK, "--model", "other"],
        vec!["show", TASK],
        vec!["log"],
        vec!["log", TASK, "--limit", "5"],
        vec!["rollback", TASK],
        vec!["rollback", TASK],
    ];
    for args in runs {
        let (_, out, err) = cli_env(&api, &args, &env).await;
        for text in [&out, &err] {
            assert!(
                !text.contains(LEAK) && !text.contains(DB_PASSWORD),
                "{args:?}: {text}"
            );
        }
    }
    let log = ok(&api, &["log"]).await;
    assert!(log.contains("tester"), "{log}");
}

#[tokio::test]
async fn f14_r02_an_unreachable_database_exits_3_without_the_url() {
    let url = "postgres://ai_media:ai_media_dev@127.0.0.1:1/none";
    let env = |name: &str| (name == "DATABASE_URL").then(|| url.to_owned());
    let args = vec!["list".to_owned()];
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = profile_cli::run(&args, &env, &mut out, &mut err).await;
    assert_eq!(code, 3);
    let text = String::from_utf8(err).unwrap();
    assert!(
        !text.contains(DB_PASSWORD) && !text.contains("127.0.0.1"),
        "{text}"
    );
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = profile_cli::run(&args, &|_| None, &mut out, &mut err).await;
    assert_eq!(code, 3);
    let bad = vec!["frobnicate".to_owned()];
    let code = profile_cli::run(&bad, &env, &mut Vec::new(), &mut Vec::new()).await;
    assert_eq!(code, 2);
}

#[tokio::test]
async fn f14_r02_file_seeds_only_missing_tasks() {
    let api = Api::new().await;
    ok(&api, &["set", TASK, "--model", "m2"]).await;
    ok(&api, &["set", TASK, "--model", "m3"]).await;
    sqlx::query("DELETE FROM ai_profile_active WHERE task = 'import.transcript'")
        .execute(&api.db.pool)
        .await
        .unwrap();
    let file = r#"{"profiles": [
        {"task": "import.ocr", "version": 1, "provider": "fake", "model": "from-file", "prompt_version": 1},
        {"task": "import.transcript", "version": 5, "provider": "fake", "model": "late", "prompt_version": 1}]}"#;
    let seed = Profiles::from_json(file).unwrap();
    let report = profiles::seed_missing(&api.db.pool, &seed, api.now())
        .await
        .unwrap();
    assert_eq!(report.differing, [TASK]);
    assert_eq!(report.seeded, ["import.transcript"]);
    let active = profiles::active(&api.db.pool, TASK).await.unwrap().unwrap();
    assert_eq!((active.version, active.model.as_str()), (3, "m3"));
    let other = profiles::active(&api.db.pool, "import.transcript")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((other.version, other.model.as_str()), (5, "late"));
    assert_eq!(
        profiles::history(&api.db.pool, TASK).await.unwrap().len(),
        3
    );
}

#[tokio::test]
async fn f14_r02_two_starts_seed_once() {
    let api = Api::new().await;
    for table in ["ai_profile_active", "ai_profile_log", "ai_profiles"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(&api.db.pool)
            .await
            .unwrap();
    }
    let seed = Profiles::built_in();
    let tasks = i64::try_from(seed.all().len()).unwrap();
    let (one, two) = tokio::join!(
        profiles::seed_missing(&api.db.pool, &seed, api.now()),
        profiles::seed_missing(&api.db.pool, &seed, api.now())
    );
    one.unwrap();
    two.unwrap();
    assert_eq!(
        api.db.count("SELECT count(*) FROM ai_profiles").await,
        tasks
    );
    assert_eq!(
        api.db.count("SELECT count(*) FROM ai_profile_active").await,
        tasks
    );
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM ai_profile_log WHERE action = 'seed'")
            .await,
        tasks
    );
}

#[tokio::test]
async fn f14_r02_two_sets_at_once_get_two_versions() {
    let api = Api::new().await;
    let change = |model: &str| Change {
        model: Some(model.to_owned()),
        ..Change::default()
    };
    let (change_a, change_b) = (change("model-a"), change("model-b"));
    let (one, two) = tokio::join!(
        profiles::set(&api.db.pool, TASK, &change_a, "a", None, api.now()),
        profiles::set(&api.db.pool, TASK, &change_b, "b", None, api.now())
    );
    let mut versions = vec![one.unwrap().version, two.unwrap().version];
    versions.sort_unstable();
    assert_eq!(versions, [2, 3]);
    let active = profiles::active(&api.db.pool, TASK).await.unwrap().unwrap();
    assert_eq!(active.version, 3);
    let last = profiles::log(&api.db.pool, Some(TASK), 1).await.unwrap();
    assert_eq!(last[0].to_version, 3);
}

#[tokio::test]
async fn f14_r02_unknown_task_gets_no_profile() {
    let api = Api::with_profiles(Profiles::empty()).await;
    let split = api
        .create("content", &support::job_body("import.page_split", None))
        .await;
    assert_eq!(split.status, 202, "{}", split.text());
    let ocr = api.create("content", &support::job_body(TASK, None)).await;
    assert_eq!(ocr.status, 422, "{}", ocr.text());
    assert_eq!(ocr.code(), "NO_PROFILE");
    let list = ok(&api, &["list"]).await;
    assert!(list.contains("no profile yet"), "{list}");
    let (code, _, err) = cli(&api, &["set", TASK, "--model", "m"]).await;
    assert_eq!(code, 1);
    assert!(err.contains("no profile yet"), "{err}");
}

#[tokio::test]
async fn f14_r02_a_handler_given_a_prompt_version_the_code_lacks_fails_internal() {
    let api = Api::new().await;
    let task = "import.detect_tests";
    let mut forced = ai_media::domain::profile::Profile::built_in(
        task,
        ai_media::domain::kinds::Capability::Llm,
    )
    .unwrap();
    forced.version = 2;
    forced.prompt_version = 2;
    api.activate(forced).await;
    let (user, import) = (Uuid::now_v7(), Uuid::now_v7());
    let key = format!("imports/{user}/{import}/{}/p001.jpg", Uuid::now_v7());
    let store = Arc::new(ai_media::adapters::object_store::MemoryStore::new());
    store.insert(&key, vec![0xff, 0xd8, 0xff, 1]);
    let body = json!({
        "kind": task,
        "priority": "now",
        "user_id": user,
        "resource": {"type": "import", "id": import},
        "input": {
            "import_id": import,
            "pages": [{"pdf_page": 1, "image_key": key}],
            "page_map": [],
        },
    });
    let reply = api.create("content", &body).await;
    assert_eq!(reply.status, 202, "{}", reply.text());
    let id = Uuid::parse_str(reply.json()["job_id"].as_str().unwrap()).unwrap();
    let adapters = Arc::new(ai_media::adapters::AdapterSet::fake());
    let handler = ai_media::handlers::detect_tests::DetectTestsHandler::new(store, adapters);
    let worker = api.worker(registry_of(task, Arc::new(handler)));
    api.drain(&worker).await;
    assert_eq!(api.state_of(id).await, "failed");
    assert_eq!(api.code_of(id).await.as_deref(), Some("INTERNAL"));
    assert_eq!(api.retryable_of(id).await, Some(false));
}
