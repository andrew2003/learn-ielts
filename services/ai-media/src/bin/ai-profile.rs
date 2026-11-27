//! `ai-profile`: see, change and roll back the AI profile of each task. The logic is in
//! `ai_media::profile_cli`.

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = ai_media::profile_cli::run(
        &args,
        &|name| std::env::var(name).ok(),
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
    .await;
    ExitCode::from(code)
}
