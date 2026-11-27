//! Work the server does on its own, with no request: it notices a lost signal, ends a pause that
//! nobody ended, closes an attempt when time is up and grades what waits for a grade.

pub mod sweeper;
