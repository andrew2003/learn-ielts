use std::process::ExitCode;

const SERVICE: &str = "content";
const DEFAULT_PORT: u16 = 8082;

fn main() -> ExitCode {
    common::server::run(SERVICE, DEFAULT_PORT, common::health::router())
}
