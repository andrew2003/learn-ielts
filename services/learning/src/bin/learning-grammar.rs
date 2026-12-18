//! `learning-grammar`: checks a folder of grammar lesson files (`check`), stores it when it is
//! clean (`load`), opens finished topics to learners by batch (`publish`) and lists what is
//! stored (`status`). Only counts, codes and checker problems are printed.

use std::path::Path;
use std::process::ExitCode;

use common::events::{Clock, SystemClock, UuidV7Generator};
use learning::config::Config;
use learning::grammar::loader::{self, Command, Folder};
use learning::startup;
use sqlx::PgPool;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = loader::parse_args(&args) else {
        eprintln!("{}", loader::USAGE);
        return ExitCode::from(2);
    };
    match command {
        Command::Check { folder } => match checked(&folder) {
            Some(found) => {
                println!("{}", loader::ok_line(&found));
                ExitCode::SUCCESS
            }
            None => ExitCode::FAILURE,
        },
        Command::Load { folder } => {
            let Some(found) = checked(&folder) else {
                return ExitCode::FAILURE;
            };
            report(load(&found).await)
        }
        Command::Publish { batch, codes } => report(publish(&batch, &codes).await),
        Command::Status => report(status().await),
    }
}

/// The folder when it is clean; otherwise the problems are printed.
fn checked(folder: &str) -> Option<Folder> {
    match loader::check_folder(Path::new(folder)) {
        Ok(found) => Some(found),
        Err(problems) => {
            for line in loader::render_problems(&problems) {
                println!("{line}");
            }
            None
        }
    }
}

fn report(result: Result<Vec<String>, String>) -> ExitCode {
    match result {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("failed: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn open() -> Result<PgPool, String> {
    let config = Config::from_env().map_err(|error| error.to_string())?;
    startup::open_database(&config)
        .await
        .map_err(|error| error.to_string())
}

async fn load(folder: &Folder) -> Result<Vec<String>, String> {
    let pool = open().await?;
    let summary = loader::load(&pool, folder, SystemClock.now(), &UuidV7Generator)
        .await
        .map_err(|error| error.to_string())?;
    Ok(summary.lines().to_vec())
}

async fn publish(batch: &str, codes: &[String]) -> Result<Vec<String>, String> {
    let pool = open().await?;
    let count = loader::publish(&pool, batch, codes, SystemClock.now())
        .await
        .map_err(|error| error.to_string())?;
    Ok(vec![format!(
        "published {count} topics in batch {}",
        batch.trim()
    )])
}

async fn status() -> Result<Vec<String>, String> {
    let pool = open().await?;
    loader::status(&pool)
        .await
        .map_err(|error| error.to_string())
}
