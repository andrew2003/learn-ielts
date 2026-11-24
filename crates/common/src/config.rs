use std::ffi::OsStr;
use std::net::{Ipv4Addr, SocketAddr};

use crate::error::StartupError;

/// `None` means `BIND_ADDR` is unset: loopback only, never a wider default.
pub fn resolve_bind_address(
    raw: Option<&OsStr>,
    default_port: u16,
) -> Result<SocketAddr, StartupError> {
    match raw {
        None => Ok(SocketAddr::from((Ipv4Addr::LOCALHOST, default_port))),
        Some(value) => value
            .to_str()
            .and_then(|text| text.parse().ok())
            .ok_or(StartupError::InvalidBindAddress),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::net::SocketAddr;
    use std::os::unix::ffi::OsStrExt;

    use super::*;
    use crate::error::StartupError;

    #[test]
    fn bind_address_defaults_to_loopback() {
        let expected: SocketAddr = "127.0.0.1:8080".parse().unwrap();
        assert_eq!(resolve_bind_address(None, 8080).unwrap(), expected);
    }

    #[test]
    fn bind_address_uses_override() {
        for raw in ["127.0.0.1:0", "0.0.0.0:9000", "[::1]:9000"] {
            let expected: SocketAddr = raw.parse().unwrap();
            let actual = resolve_bind_address(Some(OsStr::new(raw)), 8080).unwrap();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn bind_address_rejects_invalid() {
        let non_utf8 = OsStr::from_bytes(&[0xff, 0xfe]);
        let table = [
            OsStr::new(""),
            OsStr::new("abc"),
            OsStr::new("127.0.0.1"),
            OsStr::new("127.0.0.1:99999"),
            non_utf8,
        ];
        for raw in table {
            let result = resolve_bind_address(Some(raw), 8080);
            assert!(
                matches!(result, Err(StartupError::InvalidBindAddress)),
                "{raw:?}"
            );
        }
    }
}
