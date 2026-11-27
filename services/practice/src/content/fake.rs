//! A scripted `content` for tests: it answers the way the test says and remembers what it was
//! asked.

use std::sync::{Mutex, MutexGuard};

use futures_util::future::BoxFuture;
use serde_json::Value;
use uuid::Uuid;

use super::{Content, ContentError};

#[derive(Default)]
pub struct FakeContent {
    reply: Mutex<Option<Result<Value, ContentError>>>,
    asked: Mutex<Vec<(Uuid, Uuid)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakeContent {
    pub fn new() -> Self {
        Self::default()
    }

    /// The next and every following call answers `reply`.
    pub fn answer(&self, reply: Result<Value, ContentError>) {
        *lock(&self.reply) = Some(reply);
    }

    /// `(user_id, section_id)` of every call so far.
    pub fn asked(&self) -> Vec<(Uuid, Uuid)> {
        lock(&self.asked).clone()
    }
}

impl Content for FakeContent {
    fn snapshot<'a>(
        &'a self,
        user_id: Uuid,
        section_id: Uuid,
    ) -> BoxFuture<'a, Result<Value, ContentError>> {
        lock(&self.asked).push((user_id, section_id));
        let reply = lock(&self.reply)
            .clone()
            .unwrap_or(Err(ContentError::Unavailable));
        Box::pin(async move { reply })
    }
}
