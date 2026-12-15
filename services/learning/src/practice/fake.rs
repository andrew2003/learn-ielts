//! A scripted `practice` for tests: it answers the way the test says and counts the calls.

use std::sync::{Mutex, MutexGuard};

use futures_util::future::BoxFuture;
use uuid::Uuid;

use super::{ActiveExam, Practice, PracticeError};

#[derive(Default)]
pub struct FakePractice {
    reply: Mutex<Option<Result<ActiveExam, PracticeError>>>,
    asked: Mutex<Vec<Uuid>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakePractice {
    pub fn new() -> Self {
        Self::default()
    }

    /// The next and every following call answers `reply`.
    pub fn answer(&self, reply: Result<ActiveExam, PracticeError>) {
        *lock(&self.reply) = Some(reply);
    }

    /// The learner has an exam open on these sections.
    pub fn open_exam(&self, section_ids: &[Uuid]) {
        self.answer(Ok(ActiveExam {
            attempt_id: Some(Uuid::now_v7()),
            section_ids: section_ids.to_vec(),
        }));
    }

    /// The user id of every call so far.
    pub fn asked(&self) -> Vec<Uuid> {
        lock(&self.asked).clone()
    }

    pub fn calls(&self) -> usize {
        lock(&self.asked).len()
    }
}

impl Practice for FakePractice {
    fn active_exam<'a>(
        &'a self,
        user_id: Uuid,
    ) -> BoxFuture<'a, Result<ActiveExam, PracticeError>> {
        lock(&self.asked).push(user_id);
        let reply = lock(&self.reply)
            .clone()
            .unwrap_or(Err(PracticeError::Unavailable));
        Box::pin(async move { reply })
    }
}
