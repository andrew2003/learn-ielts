//! `learning-dictionary`: loads one open dictionary file into the database of `learning`
//! (`learning::importer`), or builds the system word lists from what was loaded
//! (`learning::system_decks`). Nothing is downloaded, and only counts are printed.

use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::process::ExitCode;

use common::events::{Clock, SystemClock, UuidV7Generator};
use learning::config::Config;
use learning::importer::{self, Command, Summary};
use learning::{startup, system_decks};
use sqlx::PgPool;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["decks"] {
        return build_decks().await;
    }
    let Some(command) = importer::parse_args(&args) else {
        eprintln!("{}", importer::USAGE);
        return ExitCode::from(2);
    };
    match run(&command).await {
        Ok(summary) => {
            println!(
                "{}: {} entries, {} lines skipped",
                command.source.as_str(),
                summary.entries,
                summary.skipped
            );
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("import failed: {message}");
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

/// `decks`: makes the system word lists again from the imported dictionary.
async fn build_decks() -> ExitCode {
    let built = async {
        let pool = open().await?;
        system_decks::build(&pool, SystemClock.now())
            .await
            .map_err(|error| error.to_string())
    };
    match built.await {
        Ok(built) => {
            println!("decks: {} lists, {} words", built.lists, built.words);
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("building the lists failed: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn run(command: &Command) -> Result<Summary, String> {
    let input: Box<dyn BufRead> = if command.input == "-" {
        Box::new(io::stdin().lock())
    } else {
        let file =
            File::open(&command.input).map_err(|error| format!("cannot open the file: {error}"))?;
        Box::new(BufReader::new(file))
    };
    let pool = open().await?;
    importer::import(
        &pool,
        command.source,
        input,
        SystemClock.now(),
        &UuidV7Generator,
    )
    .await
    .map_err(|error| error.to_string())
}
