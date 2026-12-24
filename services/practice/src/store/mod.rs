//! SQL. Every query on an attempt carries `user_id`, so another person's attempt is the same
//! as one that does not exist.

pub mod annotations;
pub mod attempts;
pub mod band_tables;
pub mod clock;
pub mod error;
pub mod events;
pub mod grades;
pub mod history;
pub mod idempotency;
pub mod regrades;
pub mod reveals;
pub mod save;
pub mod snapshots;
