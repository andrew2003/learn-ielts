//! Commands run on the server. They are the only way to make a staff account and to turn a
//! lost second factor off. They print ids only, never an address.

use std::future::Future;
use std::process::ExitCode;
use std::sync::Arc;

use common::audit::{self, Actor, Code, Entry};
use common::auth::Role;
use common::db::Service;
use common::events::{Clock, EnqueueError, IdGenerator, Outbox, SystemClock, UuidV7Generator};
use common::trace;
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::Config;
use crate::domain::email;
use crate::events;
use crate::startup::open_database;
use crate::store::{accounts, admin, two_factor};

const EMAIL_FLAG: &str = "--email";
const ROLE_FLAG: &str = "--role";
const ADMIN_USAGE: &str = "usage: identity create-admin --email <email>";
const STAFF_USAGE: &str = "usage: identity create-staff --email <email> --role moderator|admin";
const RESET_USAGE: &str = "usage: identity reset-2fa --email <email>";
const BAD_EMAIL: &str = "the email address is not valid";

fn fail(message: &str) -> ExitCode {
    eprintln!("identity: {message}");
    ExitCode::FAILURE
}

fn outbox() -> Outbox {
    Outbox::with_sources(
        Service::Identity,
        Arc::new(SystemClock),
        Arc::new(UuidV7Generator),
    )
}

/// The address after `--email`, normalised.
pub fn parse_email_argument(args: &[String], usage: &'static str) -> Result<String, &'static str> {
    match args {
        [flag, value] if flag == EMAIL_FLAG => email::normalize(value).map_err(|_| BAD_EMAIL),
        _ => Err(usage),
    }
}

/// `--email` and `--role` in either order.
pub fn parse_staff_arguments(args: &[String]) -> Result<(String, Role), &'static str> {
    let [first, first_value, second, second_value] = args else {
        return Err(STAFF_USAGE);
    };
    let (email, role) = match (first.as_str(), second.as_str()) {
        (EMAIL_FLAG, ROLE_FLAG) => (first_value, second_value),
        (ROLE_FLAG, EMAIL_FLAG) => (second_value, first_value),
        _ => return Err(STAFF_USAGE),
    };
    let email = email::normalize(email).map_err(|_| BAD_EMAIL)?;
    let role = Role::parse(role)
        .filter(|role| *role != Role::Learner)
        .ok_or(STAFF_USAGE)?;
    Ok((email, role))
}

/// Opens the database and runs one command on it.
fn with_database<F, Fut>(action: F) -> ExitCode
where
    F: FnOnce(PgPool) -> Fut,
    Fut: Future<Output = ExitCode>,
{
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => return fail(&error.to_string()),
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return fail("cannot start the async runtime"),
    };
    runtime.block_on(async {
        match open_database(&config).await {
            Ok(pool) => action(pool).await,
            Err(error) => fail(&error.to_string()),
        }
    })
}

enum StaffOutcome {
    /// The account is new, or it got the role now.
    Changed(Uuid),
    AlreadyExists(Uuid),
}

/// Makes sure that a staff account of `email` holds `role`. An existing account that gets the
/// role is signed out everywhere, as with any change of roles; its status stays as it is.
async fn ensure_staff(
    pool: &PgPool,
    email: &str,
    role: Role,
    action: &'static str,
) -> Result<StaffOutcome, EnqueueError> {
    let now = SystemClock.now();
    let mut transaction = pool.begin().await?;
    let new_id = UuidV7Generator.next_id();
    let created = admin::insert_staff(&mut transaction, new_id, email, now).await?;
    let id = if created {
        new_id
    } else {
        let found = accounts::find_staff(&mut transaction, email)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        accounts::get_for_update(&mut transaction, found.id).await?;
        found.id
    };
    let before = accounts::roles_of(&mut transaction, id).await?;
    if before.contains(&role) {
        return Ok(StaffOutcome::AlreadyExists(id));
    }
    admin::add_staff_role(&mut transaction, id, role, now).await?;
    let after = accounts::roles_of(&mut transaction, id).await?;
    events::sign_out_everywhere(&outbox(), &mut transaction, id, now, &trace::current()).await?;
    let entry = Entry {
        actor: Actor::System,
        action,
        target_type: "user",
        target_id: Code::from(id),
        before: if created {
            Vec::new()
        } else {
            accounts::roles_kept(&before)
        },
        after: accounts::roles_kept(&after),
        reason: None,
    };
    audit::record(&mut transaction, UuidV7Generator.next_id(), now, &entry).await?;
    transaction.commit().await?;
    Ok(StaffOutcome::Changed(id))
}

async fn make_staff(pool: PgPool, email: String, role: Role, action: &'static str) -> ExitCode {
    match ensure_staff(&pool, &email, role, action).await {
        Ok(StaffOutcome::Changed(id)) => {
            println!("{id}");
            ExitCode::SUCCESS
        }
        Ok(StaffOutcome::AlreadyExists(id)) => {
            println!("already exists: {id}");
            ExitCode::SUCCESS
        }
        Err(_) => fail("cannot write the account to the database"),
    }
}

pub fn run_create_admin(args: &[String]) -> ExitCode {
    match parse_email_argument(args, ADMIN_USAGE) {
        Ok(email) => {
            with_database(|pool| make_staff(pool, email, Role::Admin, "user.create_admin"))
        }
        Err(message) => fail(message),
    }
}

pub fn run_create_staff(args: &[String]) -> ExitCode {
    match parse_staff_arguments(args) {
        Ok((email, role)) => {
            with_database(|pool| make_staff(pool, email, role, "user.create_staff"))
        }
        Err(message) => fail(message),
    }
}

/// Removes the second factor and signs the person out. `None` when there is no such account.
async fn reset_two_factor(pool: &PgPool, email: &str) -> Result<Option<Uuid>, EnqueueError> {
    let now = SystemClock.now();
    let mut transaction = pool.begin().await?;
    let Some(user) = accounts::find_staff(&mut transaction, email).await? else {
        return Ok(None);
    };
    two_factor::remove(&mut transaction, user.id).await?;
    events::sign_out_everywhere(&outbox(), &mut transaction, user.id, now, &trace::current())
        .await?;
    let entry = Entry {
        actor: Actor::System,
        action: "user.2fa_reset",
        target_type: "user",
        target_id: Code::from(user.id),
        before: Vec::new(),
        after: Vec::new(),
        reason: None,
    };
    audit::record(&mut transaction, UuidV7Generator.next_id(), now, &entry).await?;
    transaction.commit().await?;
    Ok(Some(user.id))
}

pub fn run_reset_two_factor(args: &[String]) -> ExitCode {
    let email = match parse_email_argument(args, RESET_USAGE) {
        Ok(email) => email,
        Err(message) => return fail(message),
    };
    with_database(|pool| async move {
        match reset_two_factor(&pool, &email).await {
            Ok(Some(id)) => {
                println!("{id}");
                ExitCode::SUCCESS
            }
            Ok(None) => fail("no staff account has this address"),
            Err(_) => fail("cannot write the change to the database"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|text| (*text).to_owned()).collect()
    }

    #[test]
    fn email_argument_is_normalised() {
        assert_eq!(
            parse_email_argument(&args(&["--email", " Owner@Example.TEST "]), ADMIN_USAGE)
                .as_deref(),
            Ok("owner@example.test")
        );
    }

    #[test]
    fn missing_or_bad_arguments_are_refused() {
        for list in [
            &[][..],
            &["--email"][..],
            &["--email", "nonsense"][..],
            &["--mail", "a@b.test"][..],
            &["--email", "a@b.test", "extra"][..],
        ] {
            assert!(
                parse_email_argument(&args(list), ADMIN_USAGE).is_err(),
                "{list:?}"
            );
        }
    }

    #[test]
    fn f14_r08_staff_arguments_come_in_either_order() {
        for list in [
            &["--email", "a@b.test", "--role", "moderator"],
            &["--role", "moderator", "--email", "a@b.test"],
        ] {
            assert_eq!(
                parse_staff_arguments(&args(list)),
                Ok(("a@b.test".to_owned(), Role::Moderator))
            );
        }
        for list in [
            &["--email", "a@b.test", "--role", "learner"][..],
            &["--email", "a@b.test", "--role", "Admin"],
            &["--email", "a@b.test"],
            &["--email", "a@b.test", "--email", "c@d.test"],
        ] {
            assert!(parse_staff_arguments(&args(list)).is_err(), "{list:?}");
        }
    }
}
