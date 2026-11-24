use std::process::ExitCode;

const SERVICE: &str = "identity";
const DEFAULT_PORT: u16 = 8081;

fn main() -> ExitCode {
    common::server::run(SERVICE, DEFAULT_PORT, common::health::router())
}
