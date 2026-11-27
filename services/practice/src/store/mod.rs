//! SQL. Every query on an attempt carries `user_id`, so another person's attempt is the same
//! as one that does not exist.

pub mod annotations;
pub mod attempts;
pub mod idempotency;
pub mod save;
pub mod snapshots;
