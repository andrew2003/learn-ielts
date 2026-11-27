//! Background work: the handlers of the job kinds, and the workers that run them.

mod handler;
mod runner;

pub use handler::{JobContext, JobHandler, Registry};
pub use runner::{Worker, WorkerSettings};
