//! `identity create-admin --email <email>`: the only way to make an admin.

use std::process::ExitCode;

use common::events::UuidV7Generator;
use common::events::{Clock, IdGenerator, SystemClock};

use crate::config::Config;
use crate::domain::email;
use crate::startup::open_database;
use crate::store::admin::{AdminOutcome, create_admin};

const EMAIL_FLAG: &str = "--email";

fn fail(message: &str) -> ExitCode {
    eprintln!("identity: {message}");
    ExitCode::FAILURE
}

/// The address after `--email`, normalised.
pub fn parse_email_argument(args: &[String]) -> Result<String, &'static str> {
    match args {
        [flag, value] if flag == EMAIL_FLAG => {
            email::normalize(value).map_err(|_| "the email address is not valid")
        }
        _ => Err("usage: identity create-admin --email <email>"),
    }
}

pub fn run_create_admin(args: &[String]) -> ExitCode {
    let email = match parse_email_argument(args) {
        Ok(email) => email,
        Err(message) => return fail(message),
    };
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
        let pool = match open_database(&config).await {
            Ok(pool) => pool,
            Err(error) => return fail(&error.to_string()),
        };
        let now = SystemClock.now();
        let id = UuidV7Generator.next_id();
        match create_admin(&pool, id, &email, now).await {
            Ok(AdminOutcome::Created(id)) => {
                println!("{id}");
                ExitCode::SUCCESS
            }
            Ok(AdminOutcome::AlreadyExists(id)) => {
                println!("already exists: {id}");
                ExitCode::SUCCESS
            }
            Err(_) => fail("cannot write the account to the database"),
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
            parse_email_argument(&args(&["--email", " Owner@Example.TEST "])).as_deref(),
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
            assert!(parse_email_argument(&args(list)).is_err(), "{list:?}");
        }
    }
}
