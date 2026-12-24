#![cfg(test)]

mod support;

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::json;
use support::{Harness, database_url, get, identity_pool, patch, post, provisioned_database};
use test_support::{Bind, Process};
use uuid::Uuid;

const EXE: &str = env!("CARGO_BIN_EXE_identity");

type Case<'a> = (Vec<&'a str>, Vec<(&'a str, &'a str)>);

fn run_cli(args: &[&str], env: &[(&str, &str)]) -> test_support::Finished {
    Process::start_with_env(EXE, Bind::Unset, args, env)
        .unwrap()
        .finish()
        .unwrap()
}

async fn staff_count(pool: &sqlx::PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM users WHERE account_type = 'staff'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn f14_r06_create_admin_makes_a_staff_admin() {
    let db = provisioned_database().await;
    let url = database_url(&db);
    let email = "owner.first@example.test";

    let finished = tokio::task::spawn_blocking({
        let url = url.clone();
        move || {
            run_cli(
                &["create-admin", "--email", email],
                &[("DATABASE_URL", &url)],
            )
        }
    })
    .await
    .unwrap();

    assert_eq!(finished.code, Some(0), "{:?}", finished.stderr);
    assert!(finished.stderr.is_empty(), "{:?}", finished.stderr);
    let printed: Vec<&String> = finished
        .stdout
        .iter()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(printed.len(), 1, "{:?}", finished.stdout);
    let id = Uuid::parse_str(printed[0].trim()).unwrap();
    assert!(
        !finished.stdout.join("\n").contains(email),
        "the email is not printed"
    );

    let pool = identity_pool(&db).await;
    let rows: Vec<(Uuid, String, String)> =
        sqlx::query_as("SELECT id, account_type, email FROM users")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows, [(id, "staff".to_owned(), email.to_owned())]);
    let roles: Vec<(String, String)> = sqlx::query_as("SELECT account_type, role FROM user_roles")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(roles, [("staff".to_owned(), "admin".to_owned())]);
    let learners: i64 =
        sqlx::query_scalar("SELECT count(*) FROM users WHERE account_type = 'learner'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(learners, 0, "no learner account is made");
}

#[tokio::test]
async fn f14_r06_create_admin_twice_and_bad_input() {
    let db = provisioned_database().await;
    let url = database_url(&db);
    let env = [("DATABASE_URL", url.as_str())];

    let first = tokio::task::spawn_blocking({
        let url = url.clone();
        move || {
            run_cli(
                &["create-admin", "--email", "a@b.test"],
                &[("DATABASE_URL", &url)],
            )
        }
    })
    .await
    .unwrap();
    assert_eq!(first.code, Some(0));
    let again = tokio::task::spawn_blocking({
        let url = url.clone();
        move || {
            run_cli(
                &["create-admin", "--email", "A@B.test"],
                &[("DATABASE_URL", &url)],
            )
        }
    })
    .await
    .unwrap();
    assert_eq!(again.code, Some(0), "the same email again is not an error");
    assert!(
        again.stdout.join("\n").contains("already exists"),
        "{:?}",
        again.stdout
    );
    assert!(again.stderr.is_empty());
    let pool = identity_pool(&db).await;
    assert_eq!(staff_count(&pool).await, 1);
    let roles: i64 = sqlx::query_scalar("SELECT count(*) FROM user_roles")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(roles, 1);

    let cases: Vec<Case<'_>> = vec![
        (vec!["create-admin", "--email", "nonsense"], env.to_vec()),
        (vec!["create-admin"], env.to_vec()),
        (vec!["create-admin", "--email"], env.to_vec()),
        (vec!["create-admin", "--mail", "a@b.test"], env.to_vec()),
        (vec!["create-admin", "--email", "x@y.test"], vec![]),
        (
            vec!["create-admin", "--email", "x@y.test"],
            vec![("DATABASE_URL", "postgres://identity:x@127.0.0.1:1/none")],
        ),
        (vec!["unknown-command"], env.to_vec()),
    ];
    for (args, env) in cases {
        let owned_env: Vec<(String, String)> = env
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        let owned_args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let finished = tokio::task::spawn_blocking(move || {
            let args: Vec<&str> = owned_args.iter().map(String::as_str).collect();
            let env: Vec<(&str, &str)> = owned_env
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str()))
                .collect();
            run_cli(&args, &env)
        })
        .await
        .unwrap();
        assert_eq!(finished.code, Some(1), "{args:?}: {:?}", finished.stderr);
        assert_eq!(finished.stderr.len(), 1, "{args:?}: {:?}", finished.stderr);
        let all = format!(
            "{}\n{}",
            finished.stdout.join("\n"),
            finished.stderr.join("\n")
        );
        assert!(!all.contains("panicked"), "{args:?}: {all}");
        assert!(
            !all.contains("x@y.test") && !all.contains("nonsense@"),
            "{all}"
        );
        assert!(
            !all.contains("identity:x@"),
            "the database URL is never printed: {all}"
        );
    }
    assert_eq!(staff_count(&pool).await, 1, "bad input created nothing");
}

#[tokio::test]
async fn f14_r06_the_admin_is_a_separate_account_from_a_learner() {
    let harness = Harness::new().await;
    let email = "same.person@example.test";
    let learner = harness.sign_in(email).await;
    let url = database_url(&harness.db);

    let finished = tokio::task::spawn_blocking(move || {
        run_cli(
            &["create-admin", "--email", email],
            &[("DATABASE_URL", &url)],
        )
    })
    .await
    .unwrap();
    assert_eq!(finished.code, Some(0), "{:?}", finished.stderr);

    let admin_id = Uuid::parse_str(finished.stdout[0].trim()).unwrap();
    assert_ne!(admin_id, learner.caller.user_id);
    let learner_roles: Vec<String> =
        sqlx::query_scalar("SELECT role FROM user_roles WHERE user_id = $1")
            .bind(learner.caller.user_id)
            .fetch_all(&harness.pool)
            .await
            .unwrap();
    assert_eq!(
        learner_roles,
        ["learner"],
        "the learner account gains nothing"
    );

    harness.clock.advance(61);
    let again = harness.sign_in_device(email, "Another").await;
    assert_eq!(
        again.caller.user_id, learner.caller.user_id,
        "the email code signs in the learner account"
    );
    assert_eq!(again.body["user"]["roles"], json!(["learner"]));
    assert_eq!(staff_count(&harness.pool).await, 1);
}

fn contract_paths() -> BTreeSet<String> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/api/openapi/identity.yaml");
    let text = std::fs::read_to_string(path).unwrap();
    let mut inside = false;
    let mut paths = BTreeSet::new();
    for line in text.lines() {
        if line == "paths:" {
            inside = true;
        } else if inside && !line.starts_with(' ') && !line.is_empty() {
            break;
        } else if inside
            && let Some(path) = line.strip_prefix("  /")
            && let Some(path) = path.strip_suffix(':')
        {
            paths.insert(format!("/{path}"));
        }
    }
    paths
}

/// Paths of the contract that this service does not serve yet.
const NOT_SERVED_YET: [&str; 14] = [
    "/api/v1/auth/2fa",
    "/api/v1/auth/2fa/setup",
    "/api/v1/auth/2fa/verify",
    "/api/v1/auth/2fa/recovery",
    "/api/v1/auth/step-up",
    "/api/v1/admin/users",
    "/api/v1/admin/users/{user_id}",
    "/api/v1/admin/users/{user_id}/lock",
    "/api/v1/admin/users/{user_id}/unlock",
    "/api/v1/admin/users/{user_id}/roles",
    "/api/v1/admin/users/{user_id}/groups",
    "/api/v1/admin/groups",
    "/api/v1/admin/groups/{group_id}",
    "/internal/v1/users/{user_id}/limits",
];

#[tokio::test]
async fn f14_r06_no_api_route_can_make_an_admin() {
    let harness = Harness::new().await;
    let contract = contract_paths();
    assert_eq!(
        contract.len(),
        13 + NOT_SERVED_YET.len(),
        "twelve served routes, /health and the ones not served yet: {contract:?}"
    );
    for path in NOT_SERVED_YET {
        assert!(
            contract.contains(path),
            "{path} is listed but not in the contract"
        );
    }
    let mut expected: BTreeSet<String> = contract
        .into_iter()
        .filter(|path| path != "/health" && !NOT_SERVED_YET.contains(&path.as_str()))
        .collect();
    expected.insert("/ready".to_owned());
    let served: BTreeSet<String> = identity::api::route_paths()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        served, expected,
        "the router serves the contract's routes, /health and /ready, nothing else"
    );

    for path in [
        "/api/v1/admin/users",
        "/api/v1/admin/users/1/roles",
        "/api/v1/auth/register",
        "/api/v1/auth/admin",
        "/api/v1/auth/staff",
        "/api/v1/users",
        "/api/v1/me/roles",
        "/internal/v1/users",
        "/internal/v1/roles",
    ] {
        for request in [
            get(path),
            post(path).fresh_key().json(&json!({"roles": ["admin"]})),
        ] {
            let reply = harness.send(request).await;
            assert_eq!(reply.status, 404, "{path}");
        }
    }

    let signed = harness.sign_in("hostile@example.test").await;
    for hostile in [
        json!({"roles": ["admin"]}),
        json!({"account_type": "staff"}),
        json!({"display_name": "x", "role": "admin", "is_admin": true}),
    ] {
        let reply = harness
            .send(harness.as_user(
                patch("/api/v1/me").fresh_key().json(&hostile),
                signed.caller,
            ))
            .await;
        assert_eq!(reply.status, 422, "{hostile}");
    }
    harness.clock.advance(61);
    let asked = harness.request_otp("hostile@example.test").await;
    let challenge = asked.json()["challenge_id"].as_str().unwrap().to_owned();
    let mail_code = harness
        .mailer
        .last_code_for("hostile@example.test")
        .unwrap();
    for hostile in [
        json!({"roles": ["admin"]}),
        json!({"account_type": "staff"}),
        json!({"device": {"name": "x", "platform": "web", "app_version": "1", "roles": ["admin"]}}),
    ] {
        let mut body = json!({
            "challenge_id": challenge,
            "code": mail_code,
            "device": Harness::device_json("x"),
        });
        for (key, value) in hostile.as_object().unwrap() {
            body[key] = value.clone();
        }
        let reply = harness
            .send(post("/api/v1/auth/otp/verify").fresh_key().json(&body))
            .await;
        assert_eq!(reply.status, 422, "{hostile}");
        assert!(reply.cookie("ielts_at").is_none());
    }
    assert_eq!(staff_count(&harness.pool).await, 0, "no staff row appeared");
    let roles: Vec<String> = sqlx::query_scalar("SELECT DISTINCT role FROM user_roles")
        .fetch_all(&harness.pool)
        .await
        .unwrap();
    assert_eq!(roles, ["learner"]);
    assert_eq!(
        harness.verify(&challenge, &mail_code).await.status,
        200,
        "the refused bodies did not use up the code"
    );
}
