//! The state machine of an attempt. Pure: no clock, no database. A move that is not in the table
//! is an error, so no code path can put an attempt in a state the table does not allow.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Created,
    SoundCheck,
    Listening,
    Review2Min,
    Interrupted,
    Submitted,
    Graded,
    Expired,
    /// A practice attempt that is open: no sound check, no server clock.
    Practicing,
}

impl State {
    pub const ALL: [State; 9] = [
        State::Created,
        State::SoundCheck,
        State::Listening,
        State::Review2Min,
        State::Interrupted,
        State::Submitted,
        State::Graded,
        State::Expired,
        State::Practicing,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            State::Created => "created",
            State::SoundCheck => "sound_check",
            State::Listening => "listening",
            State::Review2Min => "review_2min",
            State::Interrupted => "interrupted",
            State::Submitted => "submitted",
            State::Graded => "graded",
            State::Expired => "expired",
            State::Practicing => "practicing",
        }
    }

    pub fn parse(text: &str) -> Option<State> {
        State::ALL.into_iter().find(|state| state.as_str() == text)
    }

    /// The answers of a submitted attempt are not graded any more and no event moves it except
    /// grading.
    pub fn is_submitted(self) -> bool {
        matches!(self, State::Submitted | State::Graded | State::Expired)
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why an attempt is submitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubmitReason {
    User,
    Timeout,
}

impl SubmitReason {
    pub fn as_str(self) -> &'static str {
        match self {
            SubmitReason::User => "user",
            SubmitReason::Timeout => "timeout",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    SoundCheckPassed,
    AudioReady,
    ExamStarted,
    AudioEnded,
    Interrupt,
    Resume,
    Submit(SubmitReason),
    Expire,
    Grade,
}

impl Event {
    pub fn name(self) -> &'static str {
        match self {
            Event::SoundCheckPassed => "sound_check_passed",
            Event::AudioReady => "audio_ready",
            Event::ExamStarted => "exam_started",
            Event::AudioEnded => "audio_ended",
            Event::Interrupt => "interrupt",
            Event::Resume => "resume",
            Event::Submit(SubmitReason::User) => "submit",
            Event::Submit(SubmitReason::Timeout) => "submit_timeout",
            Event::Expire => "expire",
            Event::Grade => "grade",
        }
    }
}

/// What the table needs to know besides the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Facts {
    pub sound_check_passed: bool,
    pub audio_ready: bool,
    /// Where `interrupted` came from.
    pub resume_state: Option<State>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("event {event:?} is not allowed in state {state}")]
pub struct InvalidTransition {
    pub state: State,
    pub event: Event,
}

/// The state after `event`. A repeated `SoundCheckPassed` or `AudioReady` stays where it is.
pub fn next(state: State, event: Event, facts: Facts) -> Result<State, InvalidTransition> {
    let invalid = InvalidTransition { state, event };
    match (state, event) {
        (State::SoundCheck, Event::SoundCheckPassed | Event::AudioReady) => Ok(State::SoundCheck),
        (State::SoundCheck, Event::ExamStarted) => {
            if facts.sound_check_passed && facts.audio_ready {
                Ok(State::Listening)
            } else {
                Err(invalid)
            }
        }
        (State::Listening, Event::AudioEnded) => Ok(State::Review2Min),
        (State::Listening | State::Review2Min, Event::Interrupt) => Ok(State::Interrupted),
        (State::Interrupted, Event::Resume) => match facts.resume_state {
            Some(back @ (State::Listening | State::Review2Min)) => Ok(back),
            _ => Err(invalid),
        },
        (
            State::Listening | State::Review2Min | State::Interrupted | State::Practicing,
            Event::Submit(_),
        ) => Ok(State::Submitted),
        (
            State::SoundCheck | State::Listening | State::Review2Min | State::Interrupted,
            Event::Expire,
        ) => Ok(State::Expired),
        (State::Submitted | State::Expired, Event::Grade) => Ok(State::Graded),
        _ => Err(invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVENTS: [Event; 10] = [
        Event::SoundCheckPassed,
        Event::AudioReady,
        Event::ExamStarted,
        Event::AudioEnded,
        Event::Interrupt,
        Event::Resume,
        Event::Submit(SubmitReason::User),
        Event::Submit(SubmitReason::Timeout),
        Event::Expire,
        Event::Grade,
    ];

    const READY: Facts = Facts {
        sound_check_passed: true,
        audio_ready: true,
        resume_state: Some(State::Listening),
    };

    /// The table written out, one row per state and event, with no catch-all.
    fn written(state: State, event: Event) -> Option<State> {
        use Event::*;
        use State::*;
        let submit = |s: State| match s {
            Listening | Review2Min | Interrupted | Practicing => Some(Submitted),
            Created | SoundCheck | Submitted | Graded | Expired => None,
        };
        match event {
            SoundCheckPassed | AudioReady => match state {
                SoundCheck => Some(SoundCheck),
                Created | Listening | Review2Min | Interrupted | Submitted | Graded | Expired
                | Practicing => None,
            },
            ExamStarted => match state {
                SoundCheck => Some(Listening),
                Created | Listening | Review2Min | Interrupted | Submitted | Graded | Expired
                | Practicing => None,
            },
            AudioEnded => match state {
                Listening => Some(Review2Min),
                Created | SoundCheck | Review2Min | Interrupted | Submitted | Graded | Expired
                | Practicing => None,
            },
            Interrupt => match state {
                Listening | Review2Min => Some(Interrupted),
                Created | SoundCheck | Interrupted | Submitted | Graded | Expired | Practicing => {
                    None
                }
            },
            Resume => match state {
                Interrupted => Some(Listening),
                Created | SoundCheck | Listening | Review2Min | Submitted | Graded | Expired
                | Practicing => None,
            },
            Submit(_) => submit(state),
            Expire => match state {
                SoundCheck | Listening | Review2Min | Interrupted => Some(Expired),
                Created | Submitted | Graded | Expired | Practicing => None,
            },
            Grade => match state {
                Submitted | Expired => Some(Graded),
                Created | SoundCheck | Listening | Review2Min | Interrupted | Graded
                | Practicing => None,
            },
        }
    }

    #[test]
    fn f03_r09_every_cell_of_state_x_event_follows_the_table() {
        for state in State::ALL {
            for event in EVENTS {
                let got = next(state, event, READY).ok();
                assert_eq!(got, written(state, event), "{state} + {event:?}");
            }
        }
        for event in EVENTS {
            assert!(
                next(State::Graded, event, READY).is_err(),
                "graded {event:?}"
            );
            assert!(
                next(State::Created, event, READY).is_err(),
                "created {event:?}"
            );
        }
        for state in [State::SoundCheck, State::Created] {
            assert!(next(state, Event::Submit(SubmitReason::User), READY).is_err());
            assert!(next(state, Event::Submit(SubmitReason::Timeout), READY).is_err());
        }
    }

    #[test]
    fn f03_r09_exam_started_needs_the_sound_check_and_the_audio() {
        let none = Facts::default();
        let only_sound = Facts {
            sound_check_passed: true,
            ..Facts::default()
        };
        let only_audio = Facts {
            audio_ready: true,
            ..Facts::default()
        };
        for facts in [none, only_sound, only_audio] {
            assert!(next(State::SoundCheck, Event::ExamStarted, facts).is_err());
        }
        assert_eq!(
            next(State::SoundCheck, Event::ExamStarted, READY),
            Ok(State::Listening)
        );
    }

    #[test]
    fn f02_r09_interrupt_returns_to_the_state_it_left() {
        for from in [State::Listening, State::Review2Min] {
            assert_eq!(next(from, Event::Interrupt, READY), Ok(State::Interrupted));
            let facts = Facts {
                resume_state: Some(from),
                ..READY
            };
            assert_eq!(next(State::Interrupted, Event::Resume, facts), Ok(from));
        }
        let lost = Facts {
            resume_state: None,
            ..READY
        };
        assert!(next(State::Interrupted, Event::Resume, lost).is_err());
        let wrong = Facts {
            resume_state: Some(State::Submitted),
            ..READY
        };
        assert!(next(State::Interrupted, Event::Resume, wrong).is_err());
        for state in State::ALL {
            if state != State::Interrupted {
                assert!(next(state, Event::Resume, READY).is_err(), "{state}");
            }
        }
    }

    #[test]
    fn submitted_states_are_the_three_that_end_the_exam() {
        let submitted: Vec<State> = State::ALL
            .into_iter()
            .filter(|state| state.is_submitted())
            .collect();
        assert_eq!(submitted, [State::Submitted, State::Graded, State::Expired]);
    }

    #[test]
    fn f02_r02_table_has_a_practicing_row_and_no_other_exit() {
        for event in EVENTS {
            let got = next(State::Practicing, event, READY).ok();
            match event {
                Event::Submit(_) => assert_eq!(got, Some(State::Submitted)),
                other => assert_eq!(got, None, "{other:?}"),
            }
        }
        assert!(!State::Practicing.is_submitted());
    }

    #[test]
    fn f02_r02_practicing_is_the_only_state_a_practice_attempt_is_created_in() {
        for state in State::ALL {
            for event in EVENTS {
                assert_ne!(next(state, event, READY).ok(), Some(State::Practicing));
            }
        }
    }

    #[test]
    fn names_round_trip() {
        for state in State::ALL {
            assert_eq!(State::parse(state.as_str()), Some(state));
        }
        assert_eq!(State::parse("nope"), None);
    }
}
