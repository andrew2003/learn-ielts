//! A scan by a ClamAV daemon over TCP (`zINSTREAM`). A daemon that refuses, hangs, closes early
//! or answers `ERROR` is an unavailable sandbox, never a clean file. The name of a found
//! signature is dropped at once.

use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::{Engine, ScanState, ScanVerdict, Scanner};
use crate::domain::codes::{JobCode, JobError};

const CHUNK: usize = 64 * 1024;
const MAX_REPLY: u64 = 4096;
pub const SCAN_TIMEOUT: Duration = Duration::from_secs(30);

pub struct ClamdScanner {
    address: String,
    timeout: Duration,
}

impl ClamdScanner {
    pub fn new(address: &str) -> Self {
        Self {
            address: address.to_owned(),
            timeout: SCAN_TIMEOUT,
        }
    }

    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    async fn ask(&self, bytes: &[u8]) -> std::io::Result<Vec<u8>> {
        let mut stream = TcpStream::connect(&self.address).await?;
        stream.write_all(b"zINSTREAM\0").await?;
        for chunk in bytes.chunks(CHUNK) {
            let length = u32::try_from(chunk.len()).unwrap_or(0);
            stream.write_all(&length.to_be_bytes()).await?;
            stream.write_all(chunk).await?;
        }
        stream.write_all(&0u32.to_be_bytes()).await?;
        stream.flush().await?;
        let mut reply = Vec::new();
        stream.take(MAX_REPLY).read_to_end(&mut reply).await?;
        Ok(reply)
    }
}

/// `stream: OK`, `<name> FOUND` or anything else (an error), with the trailing zero removed.
fn verdict_of(reply: &[u8]) -> Option<ScanState> {
    let text = String::from_utf8_lossy(reply);
    let text = text.trim_end_matches(['\0', '\n']).trim();
    if text.ends_with(" OK") {
        Some(ScanState::Clean)
    } else if text.ends_with(" FOUND") {
        Some(ScanState::Infected)
    } else {
        None
    }
}

impl Scanner for ClamdScanner {
    fn scan<'a>(&'a self, bytes: &'a [u8]) -> BoxFuture<'a, Result<ScanVerdict, JobError>> {
        Box::pin(async move {
            let unavailable = || JobError::retryable(JobCode::SandboxUnavailable);
            let reply = tokio::time::timeout(self.timeout, self.ask(bytes))
                .await
                .map_err(|_| unavailable())?
                .map_err(|_| unavailable())?;
            let state = verdict_of(&reply).ok_or_else(unavailable)?;
            Ok(ScanVerdict {
                state,
                engine: Engine::Clamd,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_are_read_without_keeping_the_name() {
        assert_eq!(verdict_of(b"stream: OK\0"), Some(ScanState::Clean));
        assert_eq!(
            verdict_of(b"stream: Some.Name FOUND\0"),
            Some(ScanState::Infected)
        );
        assert_eq!(verdict_of(b"INSTREAM size limit exceeded. ERROR\0"), None);
        assert_eq!(verdict_of(b""), None);
    }
}
