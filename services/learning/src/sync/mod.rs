//! The rules of offline sync that need no database: how far the clock of a device is from the
//! server's, and the cursor of the change feed.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use time::{Duration, OffsetDateTime};

/// A device clock may be this far off without being corrected, and a time this far ahead of
/// the server is still accepted.
pub const CLOCK_LEEWAY: Duration = Duration::minutes(2);

const CURSOR_PREFIX: &str = "seq:";

/// What to add to the times of one device.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeviceClock {
    behind: Duration,
}

impl DeviceClock {
    /// `sent_at` is the device's clock at the moment it sent the call. Without it the times are
    /// taken as they are.
    pub fn measure(sent_at: Option<OffsetDateTime>, now: OffsetDateTime) -> Self {
        let behind = sent_at
            .map(|sent_at| now - sent_at)
            .filter(|behind| behind.abs() > CLOCK_LEEWAY)
            .unwrap_or_default();
        Self { behind }
    }

    /// A corrected time is never before 1970: a clock reading that does not fit the times of the
    /// call could otherwise give a year the database cannot hold.
    pub fn correct(self, at: OffsetDateTime) -> OffsetDateTime {
        if self.behind.is_zero() {
            return at;
        }
        at.saturating_add(self.behind)
            .max(OffsetDateTime::UNIX_EPOCH)
    }

    /// The time the device reported, when [`Self::correct`] changes it.
    pub fn original(self, at: OffsetDateTime) -> Option<OffsetDateTime> {
        (!self.behind.is_zero()).then_some(at)
    }
}

pub fn encode_cursor(seq: i64) -> String {
    URL_SAFE_NO_PAD.encode(format!("{CURSOR_PREFIX}{seq}"))
}

/// The position a cursor of [`encode_cursor`] stands for.
pub fn decode_cursor(cursor: &str) -> Option<i64> {
    let text = String::from_utf8(URL_SAFE_NO_PAD.decode(cursor).ok()?).ok()?;
    text.strip_prefix(CURSOR_PREFIX)?
        .parse()
        .ok()
        .filter(|seq| *seq >= 0)
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn now() -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH + Duration::days(20_000)
    }

    #[test]
    fn f13_r01_only_a_clock_that_is_really_off_is_corrected() {
        let at = now() - Duration::hours(1);
        for off in [Duration::ZERO, CLOCK_LEEWAY, -CLOCK_LEEWAY] {
            let clock = DeviceClock::measure(Some(now() + off), now());
            assert_eq!((clock.correct(at), clock.original(at)), (at, None), "{off}");
        }
        let day = Duration::days(1);
        for off in [day, -day, CLOCK_LEEWAY + Duration::seconds(1)] {
            let clock = DeviceClock::measure(Some(now() + off), now());
            assert_eq!(clock.correct(at + off), at, "{off}");
            assert_eq!(clock.original(at + off), Some(at + off), "{off}");
        }
        assert_eq!(DeviceClock::measure(None, now()), DeviceClock::default());
    }

    #[test]
    fn f13_r01_a_corrected_time_stays_one_the_database_can_hold() {
        let last = datetime!(9999-12-31 00:00 UTC);
        let first = datetime!(0000-01-01 00:00 UTC);
        let fast = DeviceClock::measure(Some(last), now());
        assert_eq!(fast.correct(now()), OffsetDateTime::UNIX_EPOCH);
        assert_eq!(fast.correct(last), now());
        let slow = DeviceClock::measure(Some(first), now());
        assert!(slow.correct(now()) > now() + CLOCK_LEEWAY);
        assert!(slow.correct(last) > now() + CLOCK_LEEWAY);
        // A time that is not corrected is left as it was sent.
        assert_eq!(DeviceClock::default().correct(first), first);
    }

    #[test]
    fn f13_r01_a_cursor_comes_back_as_its_position() {
        for seq in [0, 1, 42, i64::MAX] {
            assert_eq!(decode_cursor(&encode_cursor(seq)), Some(seq));
        }
        assert_eq!(encode_cursor(42), "c2VxOjQy");
        for bad in ["", "nonsense", "c2VxOi0x", "c2VxOg", "NDI"] {
            assert_eq!(decode_cursor(bad), None, "{bad}");
        }
    }
}
