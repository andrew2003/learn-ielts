//! Helpers for tests that start a real service binary and talk to it over HTTP.
//! Standard library only (the optional `postgres` feature adds sqlx). Every wait has a timeout; nothing sleeps or polls.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

pub mod env;
#[cfg(feature = "nats")]
pub mod nats;
#[cfg(feature = "postgres")]
pub mod postgres;
pub mod temp_dir;

pub const TIMEOUT: Duration = Duration::from_secs(10);

const BIND_ADDR_VAR: &str = "BIND_ADDR";

/// How the child process gets its `BIND_ADDR`.
#[derive(Debug, Clone, Copy)]
pub enum Bind<'a> {
    Unset,
    Value(&'a str),
}

/// Everything a process wrote before it exited, and how it exited.
#[derive(Debug)]
pub struct Finished {
    pub code: Option<i32>,
    pub stdout: Vec<String>,
    pub stderr: Vec<String>,
}

/// A running child process. It is killed and reaped on drop, also when a test fails.
#[derive(Debug)]
pub struct Process {
    child: Child,
    stdout: Receiver<String>,
    stderr: Receiver<String>,
    stdout_lines: Vec<String>,
    stderr_lines: Vec<String>,
}

impl Process {
    pub fn start(exe: &str, bind: Bind<'_>) -> io::Result<Self> {
        Self::spawn(Command::new(exe), bind)
    }

    /// Starts with command-line `args` and exactly the environment `env`: nothing is inherited,
    /// so the settings of the machine running the test cannot leak into the process.
    pub fn start_with_env(
        exe: &str,
        bind: Bind<'_>,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> io::Result<Self> {
        let mut command = Command::new(exe);
        command.args(args).env_clear().envs(env.iter().copied());
        Self::spawn(command, bind)
    }

    fn spawn(mut command: Command, bind: Bind<'_>) -> io::Result<Self> {
        match bind {
            Bind::Unset => command.env_remove(BIND_ADDR_VAR),
            Bind::Value(value) => command.env(BIND_ADDR_VAR, value),
        };
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("child stdout is not piped"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("child stderr is not piped"))?;
        Ok(Self {
            child,
            stdout: spawn_reader(stdout),
            stderr: spawn_reader(stderr),
            stdout_lines: Vec::new(),
            stderr_lines: Vec::new(),
        })
    }

    /// Next stdout line, or an error after `TIMEOUT` or at end of output.
    pub fn next_stdout_line(&mut self) -> io::Result<String> {
        match self.stdout.recv_timeout(TIMEOUT) {
            Ok(line) => {
                self.stdout_lines.push(line.clone());
                Ok(line)
            }
            Err(RecvTimeoutError::Timeout) => Err(self.timed_out("waiting for a stdout line")),
            Err(RecvTimeoutError::Disconnected) => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "process closed stdout",
            )),
        }
    }

    /// Reads stdout until the `listening` line and returns it.
    pub fn listening_line(&mut self) -> io::Result<String> {
        loop {
            let line = self.next_stdout_line()?;
            if json_field(&line, "message").as_deref() == Some("listening") {
                return Ok(line);
            }
        }
    }

    /// Reads stdout until the `listening` line and returns the address it reports.
    pub fn listening_addr(&mut self) -> io::Result<SocketAddr> {
        let line = self.listening_line()?;
        json_field(&line, "addr")
            .and_then(|addr| addr.parse().ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no valid addr field"))
    }

    /// Reads both outputs to the end, then waits for the exit code.
    pub fn finish(&mut self) -> io::Result<Finished> {
        while self.drain_one_stdout()? {}
        while self.drain_one_stderr()? {}
        let status = self.child.wait()?;
        Ok(Finished {
            code: status.code(),
            stdout: std::mem::take(&mut self.stdout_lines),
            stderr: std::mem::take(&mut self.stderr_lines),
        })
    }

    fn drain_one_stdout(&mut self) -> io::Result<bool> {
        match self.stdout.recv_timeout(TIMEOUT) {
            Ok(line) => {
                self.stdout_lines.push(line);
                Ok(true)
            }
            Err(RecvTimeoutError::Timeout) => Err(self.timed_out("waiting for end of stdout")),
            Err(RecvTimeoutError::Disconnected) => Ok(false),
        }
    }

    fn drain_one_stderr(&mut self) -> io::Result<bool> {
        match self.stderr.recv_timeout(TIMEOUT) {
            Ok(line) => {
                self.stderr_lines.push(line);
                Ok(true)
            }
            Err(RecvTimeoutError::Timeout) => Err(self.timed_out("waiting for end of stderr")),
            Err(RecvTimeoutError::Disconnected) => Ok(false),
        }
    }

    fn timed_out(&mut self, what: &str) -> io::Error {
        let _ = self.child.kill();
        io::Error::new(io::ErrorKind::TimedOut, format!("timed out {what}"))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_reader<R: Read + Send + 'static>(source: R) -> Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(source).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    receiver
}

/// Value of a string field that sits directly in the outer object of one JSON log line.
/// Fields inside nested objects or arrays are not found. Escape sequences are returned as written.
pub fn json_field(line: &str, name: &str) -> Option<String> {
    let mut chars = line.chars().peekable();
    let mut depth = 0usize;
    while let Some(c) = chars.next() {
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            '"' => {
                let text = read_string(&mut chars);
                let is_key = depth == 1 && text == name;
                if is_key && chars.next_if_eq(&':').is_some() && chars.next_if_eq(&'"').is_some() {
                    return Some(read_string(&mut chars));
                }
            }
            _ => {}
        }
    }
    None
}

/// Reads up to the closing quote of a JSON string whose opening quote is already consumed.
fn read_string(chars: &mut impl Iterator<Item = char>) -> String {
    let mut text = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => {
                text.push(c);
                text.extend(chars.next());
            }
            _ => text.push(c),
        }
    }
    text
}

/// A parsed HTTP/1.1 response.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// One raw HTTP/1.1 request with `Connection: close`.
pub fn request(addr: SocketAddr, method: &str, path: &str) -> io::Result<Response> {
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    );
    stream.write_all(request.as_bytes())?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    parse_response(&String::from_utf8_lossy(&raw))
}

/// One raw HTTP/1.1 request with headers and a body, `Connection: close`.
pub fn request_with_body(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> io::Result<Response> {
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    parse_response(&String::from_utf8_lossy(&raw))
}

fn parse_response(raw: &str) -> io::Result<Response> {
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .ok_or_else(|| invalid("no end of headers"))?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| invalid("bad status line"))?;
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned()))
        .collect();
    Ok(Response {
        status,
        headers,
        body: body.to_owned(),
    })
}

/// Starts the binary on port 0, waits for `listening`, sends one request.
pub fn request_to_new_process(exe: &str, method: &str, path: &str) -> io::Result<Response> {
    let mut process = Process::start(exe, Bind::Value("127.0.0.1:0"))?;
    let addr = process.listening_addr()?;
    request(addr, method, path)
}

/// Holds `port` on loopback (if something else already holds it, that is fine),
/// starts the binary with `BIND_ADDR` unset and returns how it ended.
pub fn start_on_default_port(exe: &str, port: u16) -> io::Result<Finished> {
    let _held = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => Some(listener),
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => None,
        Err(error) => return Err(error),
    };
    Process::start(exe, Bind::Unset)?.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_field_reads_string_value() {
        let line = r#"{"level":"INFO","addr":"127.0.0.1:1"}"#;
        assert_eq!(json_field(line, "addr").as_deref(), Some("127.0.0.1:1"));
        assert_eq!(json_field(line, "missing"), None);
    }

    #[test]
    fn json_field_ignores_nested_objects() {
        let line = r#"{"level":"INFO","fields":{"addr":"x"}}"#;
        assert_eq!(json_field(line, "addr"), None);
        assert_eq!(json_field(line, "level").as_deref(), Some("INFO"));
    }

    #[test]
    fn json_field_ignores_text_inside_values() {
        let line = r#"{"message":"say \"addr\":\"x\" now","addr":"y"}"#;
        assert_eq!(json_field(line, "addr").as_deref(), Some("y"));
    }

    #[test]
    fn parse_response_reads_status_headers_and_body() {
        let raw = "HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\nno";
        let response = parse_response(raw).unwrap();
        assert_eq!(response.status, 404);
        assert_eq!(response.header("content-length"), Some("2"));
        assert_eq!(response.body, "no");
    }
}
