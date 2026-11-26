//! Request limits: a sliding-window counter per key, bounded in memory.
//!
//! The window is estimated from two fixed windows: the requests of the current one plus the
//! requests of the previous one, weighted by how much of it still lies inside the sliding
//! window. Memory per key is constant. A request is counted only when it is allowed, so a client
//! that keeps calling while blocked does not extend its own block.

use std::collections::HashMap;

/// Most keys held at once. A new key is refused when the table is full of live keys.
pub const MAX_KEYS: usize = 100_000;

/// Which budget a request is counted against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bucket {
    OtpRequest,
    OtpVerify,
    Refresh,
    AnonymousOther,
    UserRead,
    UserWrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub limit: u32,
    pub window_ms: u64,
}

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 60 * MINUTE_MS;

/// The numbers of the API conventions. Every one can be replaced in the configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub otp_request: Rule,
    pub otp_verify: Rule,
    pub refresh: Rule,
    pub anonymous_other: Rule,
    pub user_read: Rule,
    pub user_write: Rule,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            otp_request: Rule {
                limit: 20,
                window_ms: HOUR_MS,
            },
            otp_verify: Rule {
                limit: 30,
                window_ms: 10 * MINUTE_MS,
            },
            refresh: Rule {
                limit: 60,
                window_ms: MINUTE_MS,
            },
            anonymous_other: Rule {
                limit: 120,
                window_ms: MINUTE_MS,
            },
            user_read: Rule {
                limit: 300,
                window_ms: MINUTE_MS,
            },
            user_write: Rule {
                limit: 120,
                window_ms: MINUTE_MS,
            },
        }
    }
}

impl Limits {
    pub fn rule(&self, bucket: Bucket) -> Rule {
        match bucket {
            Bucket::OtpRequest => self.otp_request,
            Bucket::OtpVerify => self.otp_verify,
            Bucket::Refresh => self.refresh,
            Bucket::AnonymousOther => self.anonymous_other,
            Bucket::UserRead => self.user_read,
            Bucket::UserWrite => self.user_write,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    /// Seconds until a new try can succeed, at least 1.
    Limited {
        retry_after_secs: u64,
    },
}

#[derive(Debug, Clone, Copy)]
struct Counter {
    window_start: u64,
    current: u32,
    previous: u32,
}

#[derive(Debug)]
pub struct RateLimiter {
    limits: Limits,
    max_keys: usize,
    counters: HashMap<(Bucket, String), Counter>,
}

impl RateLimiter {
    pub fn new(limits: Limits) -> Self {
        Self::with_capacity(limits, MAX_KEYS)
    }

    pub fn with_capacity(limits: Limits, max_keys: usize) -> Self {
        Self {
            limits,
            max_keys,
            counters: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.counters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.counters.is_empty()
    }

    /// Checks and counts in one step; the caller holds the lock around it.
    pub fn check(&mut self, bucket: Bucket, key: &str, now_ms: u64) -> Decision {
        let rule = self.limits.rule(bucket);
        if rule.limit == 0 || rule.window_ms == 0 {
            return Decision::Limited {
                retry_after_secs: 1,
            };
        }
        let map_key = (bucket, key.to_owned());
        if !self.counters.contains_key(&map_key) && self.counters.len() >= self.max_keys {
            self.drop_expired(now_ms);
            if self.counters.len() >= self.max_keys {
                return Decision::Limited {
                    retry_after_secs: 1,
                };
            }
        }
        let counter = self.counters.entry(map_key).or_insert(Counter {
            window_start: now_ms - now_ms % rule.window_ms,
            current: 0,
            previous: 0,
        });
        roll(counter, rule.window_ms, now_ms);
        let elapsed = now_ms - counter.window_start;
        let weighted_previous = u128::from(counter.previous) * u128::from(rule.window_ms - elapsed)
            / u128::from(rule.window_ms);
        let estimate = weighted_previous + u128::from(counter.current);
        if estimate + 1 > u128::from(rule.limit) {
            let to_window_end = rule.window_ms - elapsed;
            let extra = rule.window_ms / u64::from(rule.limit);
            let wait_ms = to_window_end + if counter.previous > 0 { extra } else { 0 };
            return Decision::Limited {
                retry_after_secs: wait_ms.div_ceil(1000).max(1),
            };
        }
        counter.current += 1;
        Decision::Allowed
    }

    /// Removes keys whose two windows are both over.
    pub fn drop_expired(&mut self, now_ms: u64) {
        let limits = self.limits;
        self.counters.retain(|(bucket, _), counter| {
            let window = limits.rule(*bucket).window_ms.max(1);
            now_ms < counter.window_start + 2 * window
        });
    }
}

/// Moves the counter to the window that contains `now_ms`.
fn roll(counter: &mut Counter, window_ms: u64, now_ms: u64) {
    let start = now_ms - now_ms % window_ms;
    if start == counter.window_start {
        return;
    }
    if start == counter.window_start + window_ms {
        counter.previous = counter.current;
    } else {
        counter.previous = 0;
    }
    counter.current = 0;
    counter.window_start = start;
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_800_000_000_000;

    fn limiter(limit: u32) -> RateLimiter {
        let rule = Rule {
            limit,
            window_ms: MINUTE_MS,
        };
        RateLimiter::new(Limits {
            user_read: rule,
            ..Limits::default()
        })
    }

    #[test]
    fn exactly_the_limit_passes() {
        let mut limiter = limiter(100);
        let allowed = (0..200)
            .filter(|_| limiter.check(Bucket::UserRead, "u", START) == Decision::Allowed)
            .count();
        assert_eq!(allowed, 100);
    }

    #[test]
    fn keys_and_buckets_are_separate() {
        let mut limiter = limiter(1);
        assert_eq!(
            limiter.check(Bucket::UserRead, "a", START),
            Decision::Allowed
        );
        assert_eq!(
            limiter.check(Bucket::UserRead, "b", START),
            Decision::Allowed
        );
        assert!(matches!(
            limiter.check(Bucket::UserRead, "a", START),
            Decision::Limited { .. }
        ));
        assert_eq!(
            limiter.check(Bucket::UserWrite, "a", START),
            Decision::Allowed
        );
    }

    #[test]
    fn the_window_moves_with_the_clock() {
        let mut limiter = limiter(2);
        let start = START - START % MINUTE_MS;
        assert_eq!(
            limiter.check(Bucket::UserRead, "u", start),
            Decision::Allowed
        );
        assert_eq!(
            limiter.check(Bucket::UserRead, "u", start + 1),
            Decision::Allowed
        );
        assert!(matches!(
            limiter.check(Bucket::UserRead, "u", start + 2),
            Decision::Limited { .. }
        ));
        assert_eq!(
            limiter.check(Bucket::UserRead, "u", start + 2 * MINUTE_MS),
            Decision::Allowed
        );
    }

    #[test]
    fn a_blocked_call_is_not_counted() {
        let mut limiter = limiter(1);
        let start = START - START % MINUTE_MS;
        assert_eq!(
            limiter.check(Bucket::UserRead, "u", start),
            Decision::Allowed
        );
        for offset in 0..50 {
            assert!(matches!(
                limiter.check(Bucket::UserRead, "u", start + offset),
                Decision::Limited { .. }
            ));
        }
        assert_eq!(
            limiter.check(Bucket::UserRead, "u", start + 2 * MINUTE_MS),
            Decision::Allowed
        );
    }

    #[test]
    fn retry_after_is_whole_seconds_and_at_least_one() {
        let mut limiter = limiter(1);
        let start = START - START % MINUTE_MS;
        limiter.check(Bucket::UserRead, "u", start);
        let Decision::Limited { retry_after_secs } =
            limiter.check(Bucket::UserRead, "u", start + MINUTE_MS - 1)
        else {
            panic!("expected a limit");
        };
        assert!(retry_after_secs >= 1);
        let Decision::Limited { retry_after_secs } = limiter.check(Bucket::UserRead, "u", start)
        else {
            panic!("expected a limit");
        };
        assert_eq!(retry_after_secs, 60);
    }

    #[test]
    fn the_table_is_bounded_and_expired_keys_make_room() {
        let mut limiter = RateLimiter::with_capacity(Limits::default(), 3);
        for key in ["a", "b", "c"] {
            assert_eq!(
                limiter.check(Bucket::UserRead, key, START),
                Decision::Allowed
            );
        }
        assert!(matches!(
            limiter.check(Bucket::UserRead, "d", START),
            Decision::Limited { .. }
        ));
        assert_eq!(limiter.len(), 3);
        assert_eq!(
            limiter.check(Bucket::UserRead, "d", START + 3 * MINUTE_MS),
            Decision::Allowed
        );
        assert_eq!(limiter.len(), 1);
    }
}
