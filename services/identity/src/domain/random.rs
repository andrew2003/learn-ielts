//! Randomness is injected so tests can fix it.

pub trait RandomSource: Send + Sync {
    /// Fills `buffer` with unpredictable bytes. A source that cannot deliver must return `false`.
    fn fill(&self, buffer: &mut [u8]) -> bool;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemRandom;

impl RandomSource for SystemRandom {
    fn fill(&self, buffer: &mut [u8]) -> bool {
        getrandom::fill(buffer).is_ok()
    }
}
