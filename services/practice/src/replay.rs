//! Sending the grading events again. The rows of `practice.attempt.graded.v1` and `practice.attempt.regraded.v1` in the outbox are
//! kept for ever; arming them again makes the relay send them with their old event ids, so a
//! consumer that has handled one skips it and a consumer that was not there yet takes it. Only
//! the columns that say "waiting to be sent" change; no payload is read or logged.

use std::io::Write;

use common::db::{Service, connect};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

pub const GRADED_SUBJECT: &str = "practice.attempt.graded.v1";
pub const REGRADED_SUBJECT: &str = "practice.attempt.regraded.v1";

pub const EXIT_DONE: u8 = 0;
pub const EXIT_FAILED: u8 = 1;
pub const EXIT_USAGE: u8 = 2;

const USAGE: &str = "usage: practice-replay --user-id <uuid> | --all";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    User(Uuid),
    All,
}

/// Re-arms the graded and regraded events of `scope` for the relay and returns how many rows there are.
pub async fn replay_graded(
    pool: &PgPool,
    now: OffsetDateTime,
    scope: Scope,
) -> Result<u64, sqlx::Error> {
    let (user, all) = match scope {
        Scope::User(user) => (Some(user), false),
        Scope::All => (None, true),
    };
    let done = sqlx::query(
        "UPDATE outbox_events SET published_at = NULL, attempts = 0, next_attempt_at = $1, \
         last_error = NULL WHERE subject IN ($2, $5) AND ($3 OR user_id = $4)",
    )
    .bind(now)
    .bind(GRADED_SUBJECT)
    .bind(all)
    .bind(user)
    .bind(REGRADED_SUBJECT)
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// Exactly one of `--user-id <uuid>` and `--all`.
pub fn parse_args(args: &[String]) -> Result<Scope, String> {
    match args {
        [flag] if flag == "--all" => Ok(Scope::All),
        [flag, value] if flag == "--user-id" => Uuid::parse_str(value)
            .map(Scope::User)
            .map_err(|_| "the user id is not a UUID".to_owned()),
        _ => Err("give exactly one of --user-id <uuid> and --all".to_owned()),
    }
}

/// The command. Settings come from `DATABASE_URL` only; the text printed holds a number and
/// nothing else.
pub async fn run(
    args: &[String],
    lookup: &dyn Fn(&str) -> Option<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    let scope = match parse_args(args) {
        Ok(scope) => scope,
        Err(message) => {
            let _ = writeln!(err, "{message}\n{USAGE}");
            return EXIT_USAGE;
        }
    };
    let Some(url) = lookup("DATABASE_URL").filter(|url| !url.trim().is_empty()) else {
        let _ = writeln!(err, "DATABASE_URL is not set");
        return EXIT_FAILED;
    };
    let pool = match connect(&url, Service::Practice).await {
        Ok(pool) => pool,
        Err(_) => {
            let _ = writeln!(err, "cannot connect to the database");
            return EXIT_FAILED;
        }
    };
    match replay_graded(&pool, OffsetDateTime::now_utc(), scope).await {
        Ok(count) => {
            let _ = writeln!(out, "replayed {count} events");
            EXIT_DONE
        }
        Err(_) => {
            let _ = writeln!(err, "the events could not be armed again");
            EXIT_FAILED
        }
    }
}
