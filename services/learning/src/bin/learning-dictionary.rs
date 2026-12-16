//! `learning-dictionary`: loads one open dictionary file into the database of `learning`. The
//! logic is in `learning::importer`. Nothing is downloaded, and only counts are printed.

use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::process::ExitCode;

use common::events::{Clock, SystemClock, UuidV7Generator};
use learning::config::Config;
use learning::importer::{self, Command, Summary};
use learning::startup;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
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

async fn run(command: &Command) -> Result<Summary, String> {
    let input: Box<dyn BufRead> = if command.input == "-" {
        Box::new(io::stdin().lock())
    } else {
        let file =
            File::open(&command.input).map_err(|error| format!("cannot open the file: {error}"))?;
        Box::new(BufReader::new(file))
    };
    let config = Config::from_env().map_err(|error| error.to_string())?;
    let pool = startup::open_database(&config)
        .await
        .map_err(|error| error.to_string())?;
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
