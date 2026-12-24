//! SQL of this service's own schema. Every function that reads or writes a library record takes
//! the owner and filters on it in the statement itself: no record is read by its id alone.

use common::events::IdGenerator;
use time::OffsetDateTime;

pub mod ai_lessons;
pub mod answers;
pub mod classify;
pub mod complete;
pub mod files;
pub mod idempotency;
pub mod imports;
pub mod labels;
pub mod library;
pub mod listening_parts;
pub mod objects;
pub mod overrides;
pub mod reports;
pub mod review_queue;
pub mod reviews;
pub mod section_done;
pub mod sections;
pub mod snapshots;
pub mod suggest;
pub mod transcripts;
pub mod trash;
pub mod tree;
pub mod uploads;
pub mod word_clips;

/// The time and the id source of one write, so a test can fix both.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub now: OffsetDateTime,
    pub ids: &'a dyn IdGenerator,
}
