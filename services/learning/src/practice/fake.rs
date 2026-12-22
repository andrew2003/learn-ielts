//! A scripted `practice` for tests: it answers the way the test says and counts the calls.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use futures_util::future::BoxFuture;
use uuid::Uuid;

use super::{ActiveExam, AttemptDetail, AttemptSummary, DetailError, Practice, PracticeError};

#[derive(Default)]
pub struct FakePractice {
    reply: Mutex<Option<Result<ActiveExam, PracticeError>>>,
    asked: Mutex<Vec<Uuid>>,
    details: Mutex<HashMap<(Uuid, i32), Result<AttemptDetail, DetailError>>>,
    detail_calls: Mutex<Vec<(Uuid, Uuid, Option<i32>)>>,
    summaries: Mutex<HashMap<(Uuid, Uuid), AttemptSummary>>,
    summaries_down: Mutex<bool>,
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

    /// The grade `grade_version` of the attempt in `detail` is served as scripted.
    pub fn serve_detail(&self, detail: AttemptDetail) {
        lock(&self.details).insert((detail.attempt_id, detail.grade_version), Ok(detail));
    }

    /// The next and every following call for this grade answers `error`.
    pub fn fail_detail(&self, attempt_id: Uuid, grade_version: i32, error: DetailError) {
        lock(&self.details).insert((attempt_id, grade_version), Err(error));
    }

    /// An attempt of `user_id`.
    pub fn serve_summary(&self, user_id: Uuid, summary: AttemptSummary) {
        lock(&self.summaries).insert((user_id, summary.attempt_id), summary);
    }

    /// Summary calls answer "unavailable" while this is set.
    pub fn summaries_down(&self, down: bool) {
        *lock(&self.summaries_down) = down;
    }

    /// `(user_id, attempt_id, grade_version)` of every `attempt_detail` call so far.
    pub fn detail_calls(&self) -> Vec<(Uuid, Uuid, Option<i32>)> {
        lock(&self.detail_calls).clone()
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

    fn attempt_detail<'a>(
        &'a self,
        user_id: Uuid,
        attempt_id: Uuid,
        grade_version: Option<i32>,
    ) -> BoxFuture<'a, Result<AttemptDetail, DetailError>> {
        lock(&self.detail_calls).push((user_id, attempt_id, grade_version));
        let reply = {
            let details = lock(&self.details);
            let found = match grade_version {
                Some(version) => details.get(&(attempt_id, version)).cloned(),
                None => details
                    .iter()
                    .filter(|((attempt, _), _)| *attempt == attempt_id)
                    .max_by_key(|((_, version), _)| *version)
                    .map(|(_, reply)| reply.clone()),
            };
            match found {
                Some(Ok(detail)) if detail.user_id != user_id => Err(DetailError::NotFound),
                Some(other) => other,
                None => Err(DetailError::Unavailable),
            }
        };
        Box::pin(async move { reply })
    }

    fn attempt_summary<'a>(
        &'a self,
        user_id: Uuid,
        attempt_id: Uuid,
    ) -> BoxFuture<'a, Result<AttemptSummary, DetailError>> {
        let reply = if *lock(&self.summaries_down) {
            Err(DetailError::Unavailable)
        } else {
            lock(&self.summaries)
                .get(&(user_id, attempt_id))
                .cloned()
                .ok_or(DetailError::NotFound)
        };
        Box::pin(async move { reply })
    }
}
