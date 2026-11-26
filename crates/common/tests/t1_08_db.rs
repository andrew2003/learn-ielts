#[cfg(test)]
mod support;

use common::db::{
    MigrationError, ProvisionRequest, Service, ServiceCredential, connect, connect_with, provision,
    run_migrations,
};
use futures_util::future::join_all;
use sqlx::migrate::Migrator;
use sqlx::{Connection, PgConnection};
use support::{development_password, pool_for, provision_all, provisioned_database, sqlstate};
use test_support::postgres::TestDatabase;
use test_support::temp_dir::TempDir;

const PERMISSION_DENIED: &str = "42501";
const HOSTILE_PASSWORD: &str = "x'; DROP SCHEMA content; --";

#[tokio::test]
async fn t1_08_account_practice_cannot_read_content() {
    let database = provisioned_database().await;
    let content = pool_for(&database, Service::Content).await;
    sqlx::query("CREATE TABLE tests (id int PRIMARY KEY)")
        .execute(&content)
        .await
        .unwrap();
    sqlx::query("INSERT INTO tests (id) VALUES (1)")
        .execute(&content)
        .await
        .unwrap();
    let practice = pool_for(&database, Service::Practice).await;

    let qualified = sqlx::query("SELECT id FROM content.tests")
        .fetch_all(&practice)
        .await
        .unwrap_err();
    let unqualified = sqlx::query("SELECT id FROM tests")
        .fetch_all(&practice)
        .await
        .unwrap_err();

    assert_eq!(sqlstate(&qualified).as_deref(), Some(PERMISSION_DENIED));
    assert_eq!(sqlstate(&unqualified).as_deref(), Some("42P01"));
    let own: i64 = sqlx::query_scalar("SELECT count(*) FROM content.tests")
        .fetch_one(&content)
        .await
        .unwrap();
    assert_eq!(own, 1);
}

#[tokio::test]
async fn t1_08_account_cannot_write_in_public_or_other_schema() {
    let database = provisioned_database().await;
    let practice = pool_for(&database, Service::Practice).await;
    let content_account = Service::Content.account_with_prefix(database.role_prefix());
    let refused = [
        "CREATE TABLE public.x (a int)".to_owned(),
        "CREATE TABLE content.x (a int)".to_owned(),
        "CREATE SCHEMA evil".to_owned(),
        "CREATE TEMP TABLE scratch (a int)".to_owned(),
        format!("SET ROLE {content_account}"),
        format!("ALTER ROLE {content_account} PASSWORD 'stolen'"),
    ];

    for statement in refused {
        let error = sqlx::query(sqlx::AssertSqlSafe(statement.clone()))
            .execute(&practice)
            .await
            .unwrap_err();
        assert_eq!(
            sqlstate(&error).as_deref(),
            Some(PERMISSION_DENIED),
            "{statement}"
        );
    }
    sqlx::query("CREATE TABLE mine (a int)")
        .execute(&practice)
        .await
        .unwrap();
}

#[tokio::test]
async fn t1_08_account_cannot_connect_to_other_databases() {
    let mut database = provisioned_database().await;
    let other = database.create_extra_database().await.unwrap();
    let credentials = [ServiceCredential::development(Service::Content)];
    let mut admin_of_other = PgConnection::connect_with(&database.admin_options().database(&other))
        .await
        .unwrap();
    provision(
        &mut admin_of_other,
        &ProvisionRequest {
            database: &other,
            role_prefix: database.role_prefix(),
            credentials: &credentials,
        },
    )
    .await
    .unwrap();

    let practice =
        database.options_for_database("practice", &development_password(Service::Practice), &other);
    let content =
        database.options_for_database("content", &development_password(Service::Content), &other);
    let refused = PgConnection::connect_with(&practice).await.unwrap_err();
    let allowed = PgConnection::connect_with(&content).await;

    assert_eq!(sqlstate(&refused).as_deref(), Some(PERMISSION_DENIED));
    assert!(allowed.is_ok());
}

#[tokio::test]
async fn t1_08_provision_is_idempotent_and_parallel() {
    let database = TestDatabase::create().await.unwrap();
    for _ in 0..3 {
        provision_all(&database).await;
    }

    let runs = (0..8).map(|_| {
        let options = database.admin_options();
        let name = database.name().to_owned();
        let prefix = database.role_prefix().to_owned();
        tokio::spawn(async move {
            let credentials = ServiceCredential::development_for_all();
            let mut admin = PgConnection::connect_with(&options).await.unwrap();
            provision(
                &mut admin,
                &ProvisionRequest {
                    database: &name,
                    role_prefix: &prefix,
                    credentials: &credentials,
                },
            )
            .await
        })
    });
    for outcome in join_all(runs).await {
        outcome.unwrap().unwrap();
    }

    let mut admin = database.admin_connection().await.unwrap();
    let accounts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM pg_roles WHERE left(rolname, $1) = $2")
            .bind(i32::try_from(database.role_prefix().len()).unwrap())
            .bind(database.role_prefix())
            .fetch_one(&mut admin)
            .await
            .unwrap();
    let schemas: i64 =
        sqlx::query_scalar("SELECT count(*) FROM pg_namespace WHERE nspname = ANY($1)")
            .bind(
                Service::all()
                    .iter()
                    .map(|service| service.schema().to_owned())
                    .collect::<Vec<_>>(),
            )
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!((accounts, schemas), (5, 5));
}

#[tokio::test]
async fn t1_08_provision_survives_hostile_password() {
    let database = TestDatabase::create().await.unwrap();
    let credentials = vec![
        ServiceCredential {
            service: Service::Content,
            password: HOSTILE_PASSWORD.to_owned(),
        },
        ServiceCredential::development(Service::Practice),
    ];
    let mut admin = database.admin_connection().await.unwrap();
    provision(
        &mut admin,
        &ProvisionRequest {
            database: database.name(),
            role_prefix: database.role_prefix(),
            credentials: &credentials,
        },
    )
    .await
    .unwrap();

    let by_options = connect_with(
        database.options_for("content", HOSTILE_PASSWORD),
        Service::Content,
    )
    .await;
    let by_url = connect(
        &database.url_for("content", HOSTILE_PASSWORD),
        Service::Content,
    )
    .await;
    let wrong = connect_with(database.options_for("content", "x"), Service::Content).await;

    assert!(by_options.is_ok());
    assert!(by_url.is_ok());
    assert!(wrong.is_err());
    let schema_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'content')")
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert!(schema_exists);
}

#[tokio::test]
async fn t1_08_provision_refuses_a_bad_role_prefix() {
    let database = TestDatabase::create().await.unwrap();
    let credentials = ServiceCredential::development_for_all();
    let mut admin = database.admin_connection().await.unwrap();
    for prefix in ["Bad", "a b", "x\"y", "a;b"] {
        let result = provision(
            &mut admin,
            &ProvisionRequest {
                database: database.name(),
                role_prefix: prefix,
                credentials: &credentials,
            },
        )
        .await;
        assert!(
            matches!(result, Err(common::db::ProvisionError::InvalidRolePrefix)),
            "{prefix}"
        );
    }
}

#[tokio::test]
async fn t1_08_pool_search_path_is_the_service_schema_only() {
    let database = provisioned_database().await;
    let pool = pool_for(&database, Service::AiMedia).await;
    let path: String = sqlx::query_scalar("SHOW search_path")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(path, "ai_media");
}

struct TwoServices {
    database: TestDatabase,
    content_dir: TempDir,
    practice_dir: TempDir,
}

const CREATE_THINGS: &str = "CREATE TABLE things (id int PRIMARY KEY);\n\
                             INSERT INTO things (id) VALUES (1);\n";

#[cfg(test)]
async fn two_services() -> TwoServices {
    let database = provisioned_database().await;
    let content_dir = TempDir::new("migrations-content").unwrap();
    let practice_dir = TempDir::new("migrations-practice").unwrap();
    content_dir
        .write("20261126000001_create_things.sql", CREATE_THINGS)
        .unwrap();
    practice_dir
        .write("20261126000001_create_things.sql", CREATE_THINGS)
        .unwrap();
    TwoServices {
        database,
        content_dir,
        practice_dir,
    }
}

#[tokio::test]
async fn t1_08_migrations_run_under_service_account() {
    let setup = two_services().await;
    for (service, dir) in [
        (Service::Content, &setup.content_dir),
        (Service::Practice, &setup.practice_dir),
    ] {
        let pool = pool_for(&setup.database, service).await;
        let migrator = Migrator::new(dir.path()).await.unwrap();
        let applied = run_migrations(&pool, &migrator).await.unwrap();
        assert_eq!(applied, 1);
    }

    let mut admin = setup.database.admin_connection().await.unwrap();
    let tables: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT schemaname::text, tablename::text, tableowner::text FROM pg_tables \
         WHERE schemaname IN ('content', 'practice') ORDER BY schemaname, tablename",
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    let prefix = setup.database.role_prefix();
    let expected = |schema: &str| {
        [
            (
                schema.to_owned(),
                "_sqlx_migrations".to_owned(),
                format!("{prefix}{schema}"),
            ),
            (
                schema.to_owned(),
                "things".to_owned(),
                format!("{prefix}{schema}"),
            ),
        ]
    };
    let mut want = Vec::new();
    want.extend(expected("content"));
    want.extend(expected("practice"));
    assert_eq!(tables, want);
}

#[tokio::test]
async fn t1_08_migrations_twice_change_nothing() {
    let setup = two_services().await;
    let pool = pool_for(&setup.database, Service::Content).await;
    let migrator = Migrator::new(setup.content_dir.path()).await.unwrap();

    let first = run_migrations(&pool, &migrator).await.unwrap();
    let second = run_migrations(&pool, &migrator).await.unwrap();

    assert_eq!((first, second), (1, 0));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM things")
        .fetch_one(&pool)
        .await
        .unwrap();
    let tracked: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((rows, tracked), (1, 1));
}

#[tokio::test]
async fn t1_08_changed_applied_migration_is_refused() {
    let setup = two_services().await;
    let pool = pool_for(&setup.database, Service::Content).await;
    let migrator = Migrator::new(setup.content_dir.path()).await.unwrap();
    run_migrations(&pool, &migrator).await.unwrap();
    setup
        .content_dir
        .write(
            "20261126000001_create_things.sql",
            "CREATE TABLE things (id int PRIMARY KEY, extra text);\n",
        )
        .unwrap();
    let changed = Migrator::new(setup.content_dir.path()).await.unwrap();

    let result = run_migrations(&pool, &changed).await;

    assert!(
        matches!(
            result,
            Err(MigrationError::ChecksumMismatch {
                version: 20_261_126_000_001
            })
        ),
        "{result:?}"
    );
    let columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns \
         WHERE table_schema = 'content' AND table_name = 'things'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(columns, 1);
}

#[tokio::test]
async fn t1_08_failed_migration_leaves_nothing() {
    let database = provisioned_database().await;
    let dir = TempDir::new("migrations-broken").unwrap();
    dir.write(
        "20261126000001_half.sql",
        "CREATE TABLE first_table (id int);\nCREATE TABLE second_table (;\n",
    )
    .unwrap();
    let pool = pool_for(&database, Service::Practice).await;
    let migrator = Migrator::new(dir.path()).await.unwrap();

    let result = run_migrations(&pool, &migrator).await;

    assert!(
        matches!(result, Err(MigrationError::Migrate(_))),
        "{result:?}"
    );
    let found: Option<String> = sqlx::query_scalar("SELECT to_regclass('first_table')::text")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(found, None);
    let tracked: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tracked, 0);
}
