//! `ai-night-window`: see and change the hours of the night window. The logic is in
//! `ai_media::night_window_cli`.

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = ai_media::night_window_cli::run(
        &args,
        &|name| std::env::var(name).ok(),
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
    .await;
    ExitCode::from(code)
}
