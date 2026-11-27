//! The scanner that needs nothing installed. It knows one thing: the standard antivirus test
//! string. For any other file its honest answer is `unscanned`.

use futures_util::future::BoxFuture;

use super::{Engine, ScanState, ScanVerdict, Scanner};
use crate::domain::codes::JobError;

/// The 68-byte test string, built from two pieces so no antivirus quarantines this file.
fn test_string() -> Vec<u8> {
    let head = br"X5O!P%@AP[4\PZX54(P^)7CC)7}$EICAR";
    let tail = b"-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*";
    [head.as_slice(), tail.as_slice()].concat()
}

pub struct BuiltinScanner {
    needle: Vec<u8>,
}

impl BuiltinScanner {
    pub fn new() -> Self {
        Self {
            needle: test_string(),
        }
    }
}

impl Default for BuiltinScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl Scanner for BuiltinScanner {
    fn scan<'a>(&'a self, bytes: &'a [u8]) -> BoxFuture<'a, Result<ScanVerdict, JobError>> {
        Box::pin(async move {
            let found = bytes
                .windows(self.needle.len())
                .any(|window| window == self.needle.as_slice());
            Ok(ScanVerdict {
                state: if found {
                    ScanState::Infected
                } else {
                    ScanState::Unscanned
                },
                engine: Engine::Builtin,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_string_has_the_known_length() {
        assert_eq!(test_string().len(), 68);
    }

    #[tokio::test]
    async fn f01_r29_the_test_string_is_infected_and_the_rest_is_unscanned() {
        let scanner = BuiltinScanner::new();
        let mut file = b"%PDF-1.4 ".to_vec();
        file.extend(test_string());
        let verdict = scanner.scan(&file).await.unwrap();
        assert_eq!(verdict.state, ScanState::Infected);
        let verdict = scanner.scan(b"%PDF-1.4 hello").await.unwrap();
        assert_eq!(verdict.state, ScanState::Unscanned);
        assert_eq!(verdict.engine, Engine::Builtin);
    }
}
