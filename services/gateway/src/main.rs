use std::process::ExitCode;

const SERVICE: &str = "gateway";
const DEFAULT_PORT: u16 = 8080;

fn main() -> ExitCode {
    common::server::run(SERVICE, DEFAULT_PORT, common::health::router())
}
