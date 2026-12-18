//! The `ai-night-window` command: see and change the hours in which jobs of priority `night` may
//! run. It talks only to the database of this service and reads nothing from the environment but
//! `DATABASE_URL`. It prints no URL and no password.

use std::io::Write;

use common::db::{Service, connect, run_service_migrations};
use sqlx::PgPool;
use time::OffsetDateTime;

use crate::config::DATABASE_URL_VAR;
use crate::store::night_window::{self, Window, WindowError};

pub const EXIT_DONE: u8 = 0;
pub const EXIT_REFUSED: u8 = 1;
pub const EXIT_USAGE: u8 = 2;
pub const EXIT_NO_DATABASE: u8 = 3;

const USAGE: &str = "usage:
  ai-night-window show
  ai-night-window set --start HH:MM --end HH:MM [--tz IANA_NAME] --actor NAME
  ai-night-window enable --actor NAME
  ai-night-window disable --actor NAME";

enum Command {
    Show,
    Set {
        start: i16,
        end: i16,
        tz: Option<String>,
        actor: String,
    },
    Enable {
        actor: String,
    },
    Disable {
        actor: String,
    },
}

enum Refusal {
    Usage(&'static str),
    Refused(String),
}

fn usage(message: &'static str) -> Refusal {
    Refusal::Usage(message)
}

/// `--flag value` pairs. A flag that is not allowed, or given twice, is refused.
fn flags(args: &[String], allowed: &[&str]) -> Result<Vec<(String, String)>, Refusal> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        if !allowed.contains(&flag.as_str()) {
            return Err(usage("unknown option or argument"));
        }
        let value = iter
            .next()
            .ok_or_else(|| usage("an option is missing its value"))?;
        if pairs.iter().any(|(name, _)| name == flag) {
            return Err(usage("an option is given twice"));
        }
        pairs.push((flag.clone(), value.clone()));
    }
    Ok(pairs)
}

fn value<'a>(pairs: &'a [(String, String)], flag: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(name, _)| name == flag)
        .map(|(_, value)| value.as_str())
}

/// `HH:MM` from 00:00 to 23:59, as the minute of the day.
pub fn parse_time(text: &str) -> Option<i16> {
    let (hours, minutes) = text.split_once(':')?;
    let digits = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(hours) || !digits(minutes) {
        return None;
    }
    let hours: i16 = hours.parse().ok().filter(|h| (0..=23).contains(h))?;
    let minutes: i16 = minutes.parse().ok().filter(|m| (0..=59).contains(m))?;
    Some(hours * 60 + minutes)
}

fn clock_text(minute: i16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

fn actor_of(pairs: &[(String, String)]) -> Result<String, Refusal> {
    let actor = value(pairs, "--actor").ok_or_else(|| usage("--actor is required"))?;
    let count = actor.chars().count();
    if !(1..=night_window::MAX_ACTOR_CHARS).contains(&count) || actor.chars().any(char::is_control)
    {
        return Err(Refusal::Refused(
            "--actor must be 1 to 60 printable characters".to_owned(),
        ));
    }
    Ok(actor.to_owned())
}

fn parse(args: &[String]) -> Result<Command, Refusal> {
    let Some((name, rest)) = args.split_first() else {
        return Err(usage("no command given"));
    };
    match name.as_str() {
        "show" if rest.is_empty() => Ok(Command::Show),
        "show" => Err(usage("`show` takes no argument")),
        "set" => {
            let pairs = flags(rest, &["--start", "--end", "--tz", "--actor"])?;
            let time_of = |flag: &str| -> Result<i16, Refusal> {
                let text =
                    value(&pairs, flag).ok_or_else(|| usage("--start and --end are required"))?;
                parse_time(text).ok_or_else(|| {
                    Refusal::Refused(format!("{flag} must be a time from 00:00 to 23:59"))
                })
            };
            Ok(Command::Set {
                start: time_of("--start")?,
                end: time_of("--end")?,
                tz: value(&pairs, "--tz").map(str::to_owned),
                actor: actor_of(&pairs)?,
            })
        }
        "enable" | "disable" => {
            let pairs = flags(rest, &["--actor"])?;
            let actor = actor_of(&pairs)?;
            Ok(if name == "enable" {
                Command::Enable { actor }
            } else {
                Command::Disable { actor }
            })
        }
        _ => Err(usage("unknown command")),
    }
}

fn describe(window: &Window) -> String {
    format!(
        "{} - {}  {}  {}{}",
        clock_text(window.start_minute),
        clock_text(window.end_minute),
        window.tz,
        if window.enabled {
            "enabled"
        } else {
            "disabled"
        },
        window
            .updated_by
            .as_deref()
            .map_or_else(String::new, |actor| format!("  changed by {actor}")),
    )
}

fn refusal_of(error: &WindowError) -> Refusal {
    match error {
        WindowError::Database(_) => Refusal::Refused("the database refused the change".to_owned()),
        other => Refusal::Refused(other.to_string()),
    }
}

async fn execute(pool: &PgPool, command: Command, out: &mut dyn Write) -> Result<(), Refusal> {
    let print = |_: std::io::Error| Refusal::Refused("cannot write the output".to_owned());
    let now = OffsetDateTime::now_utc();
    let window = match command {
        Command::Show => night_window::get(pool)
            .await
            .map_err(|_| Refusal::Refused("the database cannot be read".to_owned()))?,
        Command::Set {
            start,
            end,
            tz,
            actor,
        } => night_window::set_hours(pool, start, end, tz.as_deref(), &actor, now)
            .await
            .map_err(|error| refusal_of(&error))?,
        Command::Enable { actor } => night_window::set_enabled(pool, true, &actor, now)
            .await
            .map_err(|error| refusal_of(&error))?,
        Command::Disable { actor } => night_window::set_enabled(pool, false, &actor, now)
            .await
            .map_err(|error| refusal_of(&error))?,
    };
    writeln!(out, "{}", describe(&window)).map_err(print)
}

fn report(refusal: Refusal, err: &mut dyn Write) -> u8 {
    let (message, code) = match refusal {
        Refusal::Usage(message) => (format!("{message}\n{USAGE}"), EXIT_USAGE),
        Refusal::Refused(message) => (message, EXIT_REFUSED),
    };
    let _ = writeln!(err, "{message}");
    code
}

/// Runs one command on an open database. Returns the exit code.
pub async fn run_on(
    pool: &PgPool,
    args: &[String],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    let command = match parse(args) {
        Ok(command) => command,
        Err(refusal) => return report(refusal, err),
    };
    match execute(pool, command, out).await {
        Ok(()) => EXIT_DONE,
        Err(refusal) => report(refusal, err),
    }
}

/// The whole command: parse, connect with `DATABASE_URL`, apply the service migrations, run.
pub async fn run(
    args: &[String],
    env: &dyn Fn(&str) -> Option<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    if let Err(refusal) = parse(args) {
        return report(refusal, err);
    }
    let Some(url) = env(DATABASE_URL_VAR) else {
        let _ = writeln!(err, "{DATABASE_URL_VAR} is not set");
        return EXIT_NO_DATABASE;
    };
    let pool = match connect(&url, Service::AiMedia).await {
        Ok(pool) => pool,
        Err(_) => {
            let _ = writeln!(err, "cannot reach the database");
            return EXIT_NO_DATABASE;
        }
    };
    if run_service_migrations(&pool, &crate::migrator())
        .await
        .is_err()
    {
        let _ = writeln!(err, "the database could not be prepared");
        return EXIT_NO_DATABASE;
    }
    run_on(&pool, args, out, err).await
}
