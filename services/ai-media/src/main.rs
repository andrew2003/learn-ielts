use std::process::ExitCode;

const SERVICE: &str = "ai-media";
const DEFAULT_PORT: u16 = 8085;

fn main() -> ExitCode {
    common::server::run(SERVICE, DEFAULT_PORT, common::health::router())
}
