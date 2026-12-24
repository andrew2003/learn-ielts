#![cfg(test)]

mod support;

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};
use support::{Harness, database_url, get, identity_pool, patch, post, provisioned_database, put};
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

#[tokio::test]
async fn f14_r06_no_api_route_can_make_an_admin() {
    let harness = Harness::new().await;
    let contract = contract_paths();
    let mut expected: BTreeSet<String> = contract
        .into_iter()
        .filter(|path| path != "/health")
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
    for request in [
        get("/api/v1/admin/users"),
        get("/api/v1/admin/audit/identity"),
    ] {
        let reply = harness.send(harness.as_user(request, signed.caller)).await;
        assert_eq!(reply.status, 403, "{}", reply.text());
    }
    let roles = harness
        .send(
            harness.as_user(
                put(&format!(
                    "/api/v1/admin/users/{}/roles",
                    signed.caller.user_id
                ))
                .fresh_key()
                .json(&json!({"roles": ["admin"]})),
                signed.caller,
            ),
        )
        .await;
    assert_eq!(roles.status, 403, "{}", roles.text());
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

async fn command(url: &str, args: &[&str]) -> test_support::Finished {
    let url = url.to_owned();
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    tokio::task::spawn_blocking(move || {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        run_cli(&args, &[("DATABASE_URL", &url)])
    })
    .await
    .unwrap()
}

fn assert_refused(finished: &test_support::Finished, args: &[&str]) {
    assert_eq!(finished.code, Some(1), "{args:?}: {:?}", finished.stderr);
    assert_eq!(finished.stderr.len(), 1, "{args:?}: {:?}", finished.stderr);
}

async fn roles_in_database(harness: &Harness, id: Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT role FROM user_roles WHERE user_id = $1 ORDER BY role")
        .bind(id)
        .fetch_all(&harness.pool)
        .await
        .unwrap()
}

async fn role_changes(harness: &Harness, action: &str) -> Vec<(Option<Value>, Option<Value>)> {
    sqlx::query_as("SELECT before, after FROM audit_log WHERE action = $1 ORDER BY at, id")
        .bind(action)
        .fetch_all(&harness.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn f14_r08_create_admin_adds_the_role_to_a_moderator() {
    let harness = Harness::new().await;
    let url = database_url(&harness.db);
    let email = "both.roles@example.test";
    let moderator = harness.staff(email, "moderator").await;
    let id = moderator.caller.user_id;
    let args = ["create-admin", "--email", email];

    let added = command(&url, &args).await;

    assert_eq!(added.code, Some(0), "{:?}", added.stderr);
    assert_eq!(added.stdout[0].trim(), id.to_string());
    assert_eq!(
        roles_in_database(&harness, id).await,
        ["admin", "moderator"]
    );
    assert_eq!(harness.refresh_with(&moderator.refresh).await.status, 401);
    let change = [(
        Some(json!({"roles": ["moderator"]})),
        Some(json!({"roles": ["admin", "moderator"]})),
    )];
    assert_eq!(role_changes(&harness, "user.create_admin").await, change);

    let signed = harness.sign_in_staff(email).await;
    let again = command(&url, &args).await;

    assert_eq!(again.code, Some(0), "{:?}", again.stderr);
    assert_eq!(again.stdout[0].trim(), format!("already exists: {id}"));
    assert_eq!(harness.refresh_with(&signed.refresh).await.status, 200);
    assert_eq!(role_changes(&harness, "user.create_admin").await, change);
    assert_eq!(
        harness
            .events_named("identity.session.revoked.v1")
            .await
            .len(),
        1
    );
    assert_eq!(staff_count(&harness.pool).await, 1);
}

#[tokio::test]
async fn f14_r08_a_locked_account_stays_locked_when_a_command_adds_a_role() {
    let harness = Harness::new().await;
    let url = database_url(&harness.db);
    let email = "locked.helper@example.test";
    let id = harness.make_staff(email, "admin").await;
    sqlx::query("UPDATE users SET status = 'locked' WHERE id = $1")
        .bind(id)
        .execute(&harness.pool)
        .await
        .unwrap();

    let added = command(
        &url,
        &["create-staff", "--email", email, "--role", "moderator"],
    )
    .await;

    assert_eq!(added.code, Some(0), "{:?}", added.stderr);
    assert_eq!(
        roles_in_database(&harness, id).await,
        ["admin", "moderator"]
    );
    assert_eq!(
        harness
            .count("SELECT count(*) FROM users WHERE status = 'locked'")
            .await,
        1
    );
}

#[tokio::test]
async fn f14_r08_create_staff_makes_a_moderator_or_an_admin() {
    let harness = Harness::new().await;
    let url = database_url(&harness.db);
    let email = "helper.person@example.test";
    let args = ["create-staff", "--email", email, "--role", "moderator"];

    let made = command(&url, &args).await;

    assert_eq!(made.code, Some(0), "{:?}", made.stderr);
    let id = Uuid::parse_str(made.stdout[0].trim()).unwrap();
    assert!(!made.stdout.join("\n").contains(email));
    let again = command(
        &url,
        &["create-staff", "--role", "moderator", "--email", email],
    )
    .await;
    assert_eq!(again.code, Some(0), "{:?}", again.stderr);
    assert!(
        again.stdout.join("\n").contains("already exists"),
        "{:?}",
        again.stdout
    );
    assert_eq!(roles_in_database(&harness, id).await, ["moderator"]);
    assert_eq!(
        harness.audit_rows().await,
        [(
            "user.create_staff".to_owned(),
            None,
            "system".to_owned(),
            id.to_string()
        )]
    );
    assert_eq!(
        role_changes(&harness, "user.create_staff").await,
        [(None, Some(json!({"roles": ["moderator"]})))]
    );
    let signed = harness.sign_in_staff(email).await;
    assert_eq!(signed.body["user"]["roles"], json!(["moderator"]));

    for args in [
        &["create-staff", "--email", "x@y.test"][..],
        &["create-staff", "--email", "x@y.test", "--role", "learner"],
        &["create-staff", "--email", "x@y.test", "--role", "owner"],
        &["create-staff", "--email", "nonsense", "--role", "admin"],
        &["create-staff", "--role", "admin"],
        &["reset-2fa"],
        &["reset-2fa", "--email", "nobody@example.test"],
    ] {
        assert_refused(&command(&url, args).await, args);
    }
    assert_eq!(staff_count(&harness.pool).await, 1);
}

#[tokio::test]
async fn f14_r07_reset_2fa_turns_two_step_sign_in_off() {
    let harness = Harness::new().await;
    let url = database_url(&harness.db);
    let email = "lost.phone@example.test";
    let staff = harness.staff(email, "admin").await;
    harness.enable_two_factor(&staff).await;

    let done = command(&url, &["reset-2fa", "--email", "Lost.Phone@example.test"]).await;

    assert_eq!(done.code, Some(0), "{:?}", done.stderr);
    assert_eq!(done.stdout[0].trim(), staff.caller.user_id.to_string());
    let left: i64 = harness
        .count("SELECT (SELECT count(*) FROM staff_totp) + (SELECT count(*) FROM staff_recovery_codes)")
        .await;
    assert_eq!(left, 0);
    assert_eq!(harness.refresh_with(&staff.refresh).await.status, 401);
    assert_eq!(
        harness
            .events_named("identity.session.revoked.v1")
            .await
            .len(),
        1
    );
    // The command reads the real clock and the harness does not, so rows are not ordered here.
    let rows = harness.audit_rows().await;
    assert_eq!(rows.len(), 2, "turned on, then reset: {rows:?}");
    let reset = (
        "user.2fa_reset".to_owned(),
        None,
        "system".to_owned(),
        staff.caller.user_id.to_string(),
    );
    assert!(rows.contains(&reset), "{rows:?}");
    let fresh = harness.sign_in_staff(email).await;
    harness.enable_two_factor(&fresh).await;
}

#[tokio::test]
async fn f14_r06_create_admin_is_recorded() {
    let harness = Harness::new().await;
    let url = database_url(&harness.db);

    let made = command(&url, &["create-admin", "--email", "owner@example.test"]).await;
    command(&url, &["create-admin", "--email", "owner@example.test"]).await;

    let id = made.stdout[0].trim().to_owned();
    assert_eq!(
        harness.audit_rows().await,
        [(
            "user.create_admin".to_owned(),
            None,
            "system".to_owned(),
            id
        )]
    );
}
