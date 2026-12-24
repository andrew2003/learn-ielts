#[cfg(test)]
mod support;

use common::audit::{self, Actor, Code, Entry, Filter, Value};
use common::auth::Role;
use common::db::{Service, run_service_migrations};
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use support::{pool_for, provisioned_database};
use test_support::temp_dir::TempDir;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[cfg(test)]
fn instant() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

#[cfg(test)]
fn entry(actor: Actor, action: &'static str, target: Uuid) -> Entry {
    Entry {
        actor,
        action,
        target_type: "user",
        target_id: Code::from(target),
        before: vec![("locked", Value::Bool(false))],
        after: vec![("locked", Value::Bool(true))],
        reason: None,
    }
}

#[cfg(test)]
async fn add(pool: &PgPool, id: Uuid, at: OffsetDateTime, entry: &Entry) {
    let mut tx = pool.begin().await.unwrap();
    audit::record(&mut tx, id, at, entry).await.unwrap();
    tx.commit().await.unwrap();
}

#[cfg(test)]
async fn rows(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_log")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn f14_r06_the_audit_log_cannot_be_changed() {
    let database = provisioned_database().await;
    let dir = TempDir::new("audit").unwrap();
    for service in Service::all() {
        let pool = pool_for(&database, service).await;
        let migrator = Migrator::new(dir.path()).await.unwrap();
        run_service_migrations(&pool, &migrator).await.unwrap();
        let actor = Actor::Person {
            id: Uuid::now_v7(),
            role: Role::Admin,
        };
        add(
            &pool,
            Uuid::now_v7(),
            instant(),
            &entry(actor, "user.lock", Uuid::now_v7()),
        )
        .await;

        for statement in [
            "UPDATE audit_log SET action = 'user.unlock'",
            "DELETE FROM audit_log",
            "TRUNCATE audit_log",
        ] {
            let outcome = sqlx::query(statement).execute(&pool).await;

            assert!(outcome.is_err(), "{service:?}: {statement}");
        }
        let kept: String = sqlx::query_scalar("SELECT action FROM audit_log")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(kept, "user.lock");
        assert_eq!(rows(&pool).await, 1);
    }
}

#[tokio::test]
async fn f14_r06_audit_rows_are_listed_newest_first() {
    let database = provisioned_database().await;
    let dir = TempDir::new("audit").unwrap();
    let pool = pool_for(&database, Service::Identity).await;
    let migrator = Migrator::new(dir.path()).await.unwrap();
    run_service_migrations(&pool, &migrator).await.unwrap();

    let admin = Uuid::now_v7();
    let moderator = Uuid::now_v7();
    let target = Uuid::now_v7();
    let mut first = entry(
        Actor::Person {
            id: admin,
            role: Role::Admin,
        },
        "user.lock",
        target,
    );
    first.reason = Some("é".repeat(250));
    let mut second = entry(
        Actor::Person {
            id: moderator,
            role: Role::Moderator,
        },
        "review.decide",
        target,
    );
    second.before = Vec::new();
    second.after = vec![
        ("id", Value::Id(target)),
        ("decision", Value::Code(Code::new("approve").unwrap())),
        ("count", Value::Int(3)),
        ("roles", Value::List(vec![Value::Id(admin)])),
    ];
    let third = entry(Actor::System, "user.create_staff", target);
    add(&pool, Uuid::now_v7(), instant(), &first).await;
    add(
        &pool,
        Uuid::now_v7(),
        instant() + Duration::seconds(1),
        &second,
    )
    .await;
    add(
        &pool,
        Uuid::now_v7(),
        instant() + Duration::seconds(2),
        &third,
    )
    .await;

    let all = audit::list(&pool, &Filter::default()).await.unwrap();

    let actions: Vec<&str> = all.items.iter().map(|row| row.action.as_str()).collect();
    assert_eq!(actions, ["user.create_staff", "review.decide", "user.lock"]);
    assert_eq!(all.next_cursor, None);
    let system = &all.items[0];
    assert_eq!(
        (system.actor_id, system.actor_role.as_str()),
        (None, "system")
    );
    let decided = &all.items[1];
    assert_eq!(decided.actor_role, "moderator");
    assert_eq!(decided.before, None);
    assert_eq!(
        decided.after,
        Some(serde_json::json!({
            "id": target, "decision": "approve", "count": 3, "roles": [admin],
        }))
    );
    let locked = &all.items[2];
    assert_eq!(locked.actor_id, Some(admin));
    assert_eq!(locked.target_id, target.to_string());
    assert_eq!(locked.at, "2027-01-15T08:00:00Z");
    assert_eq!(locked.reason.as_deref(), Some("é".repeat(200).as_str()));
    assert!(!locked.trace_id.is_empty());

    let filter = Filter {
        limit: 2,
        ..Filter::default()
    };
    let page = audit::list(&pool, &filter).await.unwrap();
    assert_eq!(page.items.len(), 2);
    let cursor = page.next_cursor.unwrap();
    let filter = Filter {
        limit: 2,
        cursor: Some(audit::decode_cursor(&cursor).unwrap()),
        ..Filter::default()
    };
    let rest = audit::list(&pool, &filter).await.unwrap();
    assert_eq!(rest.items.len(), 1);
    assert_eq!(rest.items[0].action, "user.lock");
    assert_eq!(rest.next_cursor, None);

    let by_actor = Filter {
        actor_id: Some(moderator),
        ..Filter::default()
    };
    assert_eq!(audit::list(&pool, &by_actor).await.unwrap().items.len(), 1);
    let by_action = Filter {
        action: Some("user.lock".to_owned()),
        ..Filter::default()
    };
    assert_eq!(audit::list(&pool, &by_action).await.unwrap().items.len(), 1);
}

#[tokio::test]
async fn f14_r06_a_rolled_back_change_leaves_no_audit_row() {
    let database = provisioned_database().await;
    let dir = TempDir::new("audit").unwrap();
    let pool = pool_for(&database, Service::Content).await;
    let migrator = Migrator::new(dir.path()).await.unwrap();
    run_service_migrations(&pool, &migrator).await.unwrap();

    let mut tx = pool.begin().await.unwrap();
    audit::record(
        &mut tx,
        Uuid::now_v7(),
        instant(),
        &entry(Actor::System, "user.lock", Uuid::now_v7()),
    )
    .await
    .unwrap();
    tx.rollback().await.unwrap();

    assert_eq!(rows(&pool).await, 0);
}
