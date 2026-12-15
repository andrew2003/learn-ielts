//! The level of dictation practice (F03-R13, F03-R21). Pure: no database, no clock.

/// Sentences in a row at or above this ratio count toward going up.
pub const UP_RATIO: f64 = 0.85;
/// Sentences in a row below this ratio count toward going down.
pub const DOWN_RATIO: f64 = 0.50;
/// Good sentences in a row that raise the level.
pub const UP_AFTER: i16 = 3;
/// Poor sentences in a row that lower the level.
pub const DOWN_AFTER: i16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Words,
    Half,
    Full,
}

impl Level {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Words => "words",
            Self::Half => "half",
            Self::Full => "full",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "words" => Some(Self::Words),
            "half" => Some(Self::Half),
            "full" => Some(Self::Full),
            _ => None,
        }
    }

    const fn up(self) -> Option<Self> {
        match self {
            Self::Words => Some(Self::Half),
            Self::Half => Some(Self::Full),
            Self::Full => None,
        }
    }

    const fn down(self) -> Option<Self> {
        match self {
            Self::Words => None,
            Self::Half => Some(Self::Words),
            Self::Full => Some(Self::Half),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Raise,
    Lower,
    Keep,
}

impl Change {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Raise => "raise",
            Self::Lower => "lower",
            Self::Keep => "keep",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "raise" => Some(Self::Raise),
            "lower" => Some(Self::Lower),
            "keep" => Some(Self::Keep),
            _ => None,
        }
    }
}

/// What the server keeps for one learner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub level: Level,
    pub up_streak: i16,
    pub down_streak: i16,
}

impl State {
    pub const START: Self = Self {
        level: Level::Words,
        up_streak: 0,
        down_streak: 0,
    };
}

/// The state after one saved sentence, the level to practise next and what changed.
/// A sentence at another level than the current one moves nothing.
pub fn apply(state: State, level: Level, ratio: f64) -> (State, Level, Change) {
    if level != state.level {
        return (state, state.level, Change::Keep);
    }
    if ratio >= UP_RATIO {
        let up_streak = state.up_streak + 1;
        if up_streak >= UP_AFTER {
            return match state.level.up() {
                Some(next) => (
                    State {
                        level: next,
                        up_streak: 0,
                        down_streak: 0,
                    },
                    next,
                    Change::Raise,
                ),
                None => (
                    State {
                        up_streak: 0,
                        down_streak: 0,
                        ..state
                    },
                    state.level,
                    Change::Keep,
                ),
            };
        }
        return (
            State {
                up_streak,
                down_streak: 0,
                ..state
            },
            state.level,
            Change::Keep,
        );
    }
    if ratio < DOWN_RATIO {
        let down_streak = state.down_streak + 1;
        if down_streak >= DOWN_AFTER {
            return match state.level.down() {
                Some(next) => (
                    State {
                        level: next,
                        up_streak: 0,
                        down_streak: 0,
                    },
                    next,
                    Change::Lower,
                ),
                None => (
                    State {
                        up_streak: 0,
                        down_streak: 0,
                        ..state
                    },
                    state.level,
                    Change::Keep,
                ),
            };
        }
        return (
            State {
                up_streak: 0,
                down_streak,
                ..state
            },
            state.level,
            Change::Keep,
        );
    }
    (
        State {
            up_streak: 0,
            down_streak: 0,
            ..state
        },
        state.level,
        Change::Keep,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(start: Level, steps: &[(Level, f64)]) -> Vec<(Level, Change)> {
        let mut state = State {
            level: start,
            ..State::START
        };
        steps
            .iter()
            .map(|&(level, ratio)| {
                let (next_state, next, change) = apply(state, level, ratio);
                state = next_state;
                (next, change)
            })
            .collect()
    }

    #[test]
    fn three_good_raise_and_counters_restart() {
        let r = run(Level::Words, &[(Level::Words, 0.9); 5]);
        assert_eq!(r[1], (Level::Words, Change::Keep));
        assert_eq!(r[2], (Level::Half, Change::Raise));
        assert_eq!(r[3], (Level::Half, Change::Keep));
    }

    #[test]
    fn two_poor_lower() {
        let r = run(Level::Half, &[(Level::Half, 0.4), (Level::Half, 0.49)]);
        assert_eq!(r[1], (Level::Words, Change::Lower));
        let r = run(
            Level::Half,
            &[(Level::Half, 0.4), (Level::Half, 0.6), (Level::Half, 0.4)],
        );
        assert!(
            r.iter()
                .all(|&(l, c)| l == Level::Half && c == Change::Keep)
        );
    }

    #[test]
    fn middle_band_resets_and_boundaries() {
        let r = run(
            Level::Words,
            &[
                (Level::Words, 0.9),
                (Level::Words, 0.9),
                (Level::Words, 0.7),
                (Level::Words, 0.9),
                (Level::Words, 0.9),
                (Level::Words, 0.9),
            ],
        );
        assert_eq!(r[4].1, Change::Keep);
        assert_eq!(r[5], (Level::Half, Change::Raise));
        let up = run(Level::Words, &[(Level::Words, 0.85); 3]);
        assert_eq!(up[2].1, Change::Raise);
        let not_up = run(Level::Words, &[(Level::Words, 0.8499); 3]);
        assert_eq!(not_up[2].1, Change::Keep);
        let not_down = run(Level::Half, &[(Level::Half, 0.50); 2]);
        assert_eq!(not_down[1].1, Change::Keep);
        let down = run(Level::Half, &[(Level::Half, 0.4999); 2]);
        assert_eq!(down[1].1, Change::Lower);
    }

    #[test]
    fn edges_keep() {
        let r = run(Level::Full, &[(Level::Full, 1.0); 3]);
        assert_eq!(r[2], (Level::Full, Change::Keep));
        let r = run(Level::Words, &[(Level::Words, 0.0); 2]);
        assert_eq!(r[1], (Level::Words, Change::Keep));
    }

    #[test]
    fn other_level_moves_nothing() {
        let r = run(Level::Words, &[(Level::Half, 0.95); 3]);
        assert!(
            r.iter()
                .all(|&(l, c)| l == Level::Words && c == Change::Keep)
        );
    }
}
