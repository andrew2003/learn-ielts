use std::process::ExitCode;

const SERVICE: &str = "practice";
const DEFAULT_PORT: u16 = 8083;

fn main() -> ExitCode {
    common::server::run(SERVICE, DEFAULT_PORT, common::health::router())
}
