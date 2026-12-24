//! The `ai-profile` command. It talks only to the database of this service, never to the network,
//! and reads nothing from the environment but `DATABASE_URL` and `USER`. It prints no URL, no
//! password and no value that was refused.

use std::io::Write;

use common::db::{Service, connect, run_service_migrations};
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::config::DATABASE_URL_VAR;
use crate::domain::flow::is_grading;
use crate::domain::kinds::{KINDS, kind_info};
use crate::domain::profile::Profile;
use crate::store::profiles::{self, Change, ProfileStoreError};

pub const EXIT_DONE: u8 = 0;
pub const EXIT_REFUSED: u8 = 1;
pub const EXIT_USAGE: u8 = 2;
pub const EXIT_NO_DATABASE: u8 = 3;

const DEFAULT_LOG_LIMIT: i64 = 20;
const MAX_LOG_LIMIT: i64 = 200;
const MAX_ACTOR_CHARS: usize = 60;
const FALLBACK_ACTOR: &str = "cli";
const USAGE: &str = "usage:
  ai-profile list
  ai-profile show <task>
  ai-profile set <task> [--provider P] [--model M] [--prompt-version N] [--param key=value]...
                        [--mode now|minutes|night] [--reason TEXT] [--actor NAME]
  ai-profile rollback <task> [--to VERSION] [--reason TEXT] [--actor NAME]
  ai-profile log [<task>] [--limit N]";

enum Command {
    List,
    Show {
        task: String,
    },
    Set {
        task: String,
        change: Change,
        reason: Option<String>,
        actor: Option<String>,
    },
    Rollback {
        task: String,
        to: Option<u32>,
        reason: Option<String>,
        actor: Option<String>,
    },
    Log {
        task: Option<String>,
        limit: i64,
    },
}

/// What went wrong before the database was reached.
enum Refusal {
    Usage(&'static str),
    Refused(String),
}

fn usage(message: &'static str) -> Refusal {
    Refusal::Usage(message)
}

/// Reads the values of `--flag value` pairs. A flag that is not in `allowed` is refused.
struct Flags {
    pairs: Vec<(String, String)>,
}

impl Flags {
    fn parse(args: &[String], allowed: &[&str]) -> Result<Self, Refusal> {
        let mut pairs = Vec::new();
        let mut iter = args.iter();
        while let Some(flag) = iter.next() {
            if !allowed.contains(&flag.as_str()) {
                return Err(usage("unknown option or argument"));
            }
            let value = iter
                .next()
                .ok_or_else(|| usage("an option is missing its value"))?;
            pairs.push((flag.clone(), value.clone()));
        }
        Ok(Self { pairs })
    }

    fn all<'a>(&'a self, flag: &'a str) -> impl Iterator<Item = &'a str> {
        self.pairs
            .iter()
            .filter(move |(name, _)| name == flag)
            .map(|(_, value)| value.as_str())
    }

    fn one(&self, flag: &str) -> Result<Option<String>, Refusal> {
        let mut values = self.all(flag);
        let first = values.next().map(str::to_owned);
        if values.next().is_some() {
            return Err(usage("an option is given twice"));
        }
        Ok(first)
    }
}

fn parse_param(text: &str) -> Result<(String, Option<Value>), Refusal> {
    let (key, value) = text
        .split_once('=')
        .ok_or_else(|| usage("--param must look like key=value"))?;
    if value.is_empty() {
        return Ok((key.to_owned(), None));
    }
    let parsed = serde_json::from_str::<Value>(value).unwrap_or_else(|_| Value::from(value));
    Ok((key.to_owned(), Some(parsed)))
}

fn number(text: &str, what: &'static str) -> Result<u32, Refusal> {
    text.parse::<u32>().map_err(|_| usage(what))
}

fn parse(args: &[String]) -> Result<Command, Refusal> {
    let Some((name, rest)) = args.split_first() else {
        return Err(usage("no command given"));
    };
    match name.as_str() {
        "list" if rest.is_empty() => Ok(Command::List),
        "list" => Err(usage("`list` takes no argument")),
        "show" => match rest {
            [task] => Ok(Command::Show { task: task.clone() }),
            _ => Err(usage("`show` takes one task")),
        },
        "set" => {
            let (task, flags) = rest
                .split_first()
                .ok_or_else(|| usage("`set` needs a task"))?;
            let flags = Flags::parse(
                flags,
                &[
                    "--provider",
                    "--model",
                    "--prompt-version",
                    "--param",
                    "--mode",
                    "--reason",
                    "--actor",
                ],
            )?;
            let mut change = Change {
                provider: flags.one("--provider")?,
                model: flags.one("--model")?,
                mode: flags.one("--mode")?,
                ..Change::default()
            };
            if let Some(text) = flags.one("--prompt-version")? {
                change.prompt_version =
                    Some(number(&text, "--prompt-version must be a whole number")?);
            }
            for text in flags.all("--param") {
                change.params.push(parse_param(text)?);
            }
            Ok(Command::Set {
                task: task.clone(),
                change,
                reason: flags.one("--reason")?,
                actor: flags.one("--actor")?,
            })
        }
        "rollback" => {
            let (task, flags) = rest
                .split_first()
                .ok_or_else(|| usage("`rollback` needs a task"))?;
            let flags = Flags::parse(flags, &["--to", "--reason", "--actor"])?;
            let to = match flags.one("--to")? {
                Some(text) => Some(number(&text, "--to must be a whole number")?),
                None => None,
            };
            Ok(Command::Rollback {
                task: task.clone(),
                to,
                reason: flags.one("--reason")?,
                actor: flags.one("--actor")?,
            })
        }
        "log" => {
            let (task, flag_args) = match rest.split_first() {
                Some((first, others)) if !first.starts_with("--") => (Some(first.clone()), others),
                _ => (None, rest),
            };
            let flags = Flags::parse(flag_args, &["--limit"])?;
            let limit = match flags.one("--limit")? {
                Some(text) => i64::from(number(&text, "--limit must be a whole number")?),
                None => DEFAULT_LOG_LIMIT,
            };
            Ok(Command::Log {
                task,
                limit: limit.clamp(1, MAX_LOG_LIMIT),
            })
        }
        _ => Err(usage("unknown command")),
    }
}

fn check_task(task: &str) -> Result<(), Refusal> {
    match kind_info(task) {
        None => Err(Refusal::Refused("that is not a known task".to_owned())),
        Some(info) if !info.capability.needs_profile() => Err(Refusal::Refused(format!(
            "`{task}` is not an AI task and has no profile"
        ))),
        Some(_) => Ok(()),
    }
}

fn clean_actor(
    actor: Option<String>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<String, Refusal> {
    let valid = |text: &str| {
        let count = text.chars().count();
        (1..=MAX_ACTOR_CHARS).contains(&count) && !text.chars().any(char::is_control)
    };
    match actor {
        Some(actor) if valid(&actor) => Ok(actor),
        Some(_) => Err(Refusal::Refused(
            "--actor must be 1 to 60 printable characters".to_owned(),
        )),
        None => Ok(env("USER")
            .filter(|user| valid(user))
            .unwrap_or_else(|| FALLBACK_ACTOR.to_owned())),
    }
}

fn when(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

fn line(profile: &Profile) -> String {
    format!(
        "{}  v{}  {}  {}  prompt v{}  {}",
        profile.task,
        profile.version,
        profile.provider,
        profile.model,
        profile.prompt_version,
        profile.mode
    )
}

fn store_refusal(error: &ProfileStoreError) -> Refusal {
    match error {
        ProfileStoreError::Database(_) => {
            Refusal::Refused("the database refused the change".to_owned())
        }
        other => Refusal::Refused(other.to_string()),
    }
}

async fn execute(
    pool: &PgPool,
    command: Command,
    actor_env: &dyn Fn(&str) -> Option<String>,
    out: &mut dyn Write,
) -> Result<(), Refusal> {
    let database = |_: sqlx::Error| Refusal::Refused("the database cannot be read".to_owned());
    let print = |_: std::io::Error| Refusal::Refused("cannot write the output".to_owned());
    match command {
        Command::List => {
            let active = profiles::list_active(pool).await.map_err(database)?;
            for kind in KINDS.iter().filter(|kind| kind.capability.needs_profile()) {
                match active.iter().find(|profile| profile.task == kind.name) {
                    Some(profile) => writeln!(out, "{}", line(profile)).map_err(print)?,
                    None => writeln!(out, "{}  no profile yet", kind.name).map_err(print)?,
                }
            }
        }
        Command::Show { task } => {
            check_task(&task)?;
            let history = profiles::history(pool, &task).await.map_err(database)?;
            let Some(current) = history.iter().find(|version| version.active) else {
                writeln!(out, "{task}  no profile yet").map_err(print)?;
                return Ok(());
            };
            writeln!(out, "{}", line(&current.profile)).map_err(print)?;
            let params = Value::Object(current.profile.params.clone());
            writeln!(out, "params {params}").map_err(print)?;
            writeln!(out, "history:").map_err(print)?;
            for version in &history {
                writeln!(
                    out,
                    "{} v{}  {}  {}  prompt v{}  {}  {}  {}",
                    if version.active { "*" } else { " " },
                    version.profile.version,
                    version.profile.provider,
                    version.profile.model,
                    version.profile.prompt_version,
                    when(version.created_at),
                    version.created_by,
                    version.reason.as_deref().unwrap_or("-"),
                )
                .map_err(print)?;
            }
        }
        Command::Set {
            task,
            change,
            reason,
            actor,
        } => {
            if is_grading(&task) {
                return Err(store_refusal(&ProfileStoreError::CalibrationRequired {
                    task,
                }));
            }
            check_task(&task)?;
            let actor = clean_actor(actor, actor_env)?;
            let profile = profiles::set(
                pool,
                &task,
                &change,
                &actor,
                reason.as_deref(),
                OffsetDateTime::now_utc(),
            )
            .await
            .map_err(|error| store_refusal(&error))?;
            writeln!(out, "{task}: version {} is now active", profile.version).map_err(print)?;
        }
        Command::Rollback {
            task,
            to,
            reason,
            actor,
        } => {
            check_task(&task)?;
            let actor = clean_actor(actor, actor_env)?;
            let profile = profiles::rollback(
                pool,
                &task,
                to,
                &actor,
                reason.as_deref(),
                OffsetDateTime::now_utc(),
            )
            .await
            .map_err(|error| store_refusal(&error))?;
            writeln!(out, "{task}: version {} is active again", profile.version).map_err(print)?;
        }
        Command::Log { task, limit } => {
            if let Some(task) = &task {
                check_task(task)?;
            }
            let lines = profiles::log(pool, task.as_deref(), limit)
                .await
                .map_err(database)?;
            for entry in lines {
                writeln!(
                    out,
                    "{}  {}  {}  {}->v{}  {}  {}",
                    when(entry.at),
                    entry.task,
                    entry.action,
                    entry
                        .from_version
                        .map_or_else(|| "-".to_owned(), |version| format!("v{version}")),
                    entry.to_version,
                    entry.actor,
                    entry.reason.as_deref().unwrap_or("-"),
                )
                .map_err(print)?;
            }
        }
    }
    Ok(())
}

/// Runs one command on an open database. Returns the exit code.
pub async fn run_on(
    pool: &PgPool,
    args: &[String],
    env: &dyn Fn(&str) -> Option<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    let command = match parse(args) {
        Ok(command) => command,
        Err(refusal) => return report(refusal, err),
    };
    match execute(pool, command, env, out).await {
        Ok(()) => EXIT_DONE,
        Err(refusal) => report(refusal, err),
    }
}

fn report(refusal: Refusal, err: &mut dyn Write) -> u8 {
    let (message, code) = match refusal {
        Refusal::Usage(message) => (format!("{message}\n{USAGE}"), EXIT_USAGE),
        Refusal::Refused(message) => (message, EXIT_REFUSED),
    };
    let _ = writeln!(err, "{message}");
    code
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
        let _ = writeln!(err, "cannot update the database schema");
        return EXIT_NO_DATABASE;
    }
    run_on(&pool, args, env, out, err).await
}
