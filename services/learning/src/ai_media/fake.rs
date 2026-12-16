//! A scripted `ai-media` for tests: it answers the way the test says and remembers the jobs it
//! was asked to make.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use futures_util::future::BoxFuture;
use uuid::Uuid;

use super::{AiMedia, AiMediaError, JobState, TranslateJob, Translated};

/// What the next jobs do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Behaviour {
    /// Done at once; every asked language is written as `VI:<text>` / `EN:<text>`.
    Translate,
    /// Done at once, but these sentences are left out of the items.
    Skip(Vec<Uuid>),
    /// Never done.
    Pending,
    Failed,
    /// Done, with no items (the model gave no usable answer).
    Empty,
    /// The job cannot be made.
    Create(AiMediaError),
    /// The job is made but its result cannot be read.
    Result(AiMediaError),
}

pub struct FakeAiMedia {
    behaviour: Mutex<Behaviour>,
    jobs: Mutex<Vec<TranslateJob>>,
    ids: Mutex<BTreeMap<Uuid, usize>>,
    polls: Mutex<u32>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Default for FakeAiMedia {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeAiMedia {
    pub fn new() -> Self {
        Self {
            behaviour: Mutex::new(Behaviour::Translate),
            jobs: Mutex::new(Vec::new()),
            ids: Mutex::new(BTreeMap::new()),
            polls: Mutex::new(0),
        }
    }

    pub fn behave(&self, behaviour: Behaviour) {
        *lock(&self.behaviour) = behaviour;
    }

    /// Every job made so far.
    pub fn jobs(&self) -> Vec<TranslateJob> {
        lock(&self.jobs).clone()
    }

    /// How many times a result was read.
    pub fn polls(&self) -> u32 {
        *lock(&self.polls)
    }
}

impl AiMedia for FakeAiMedia {
    fn create_job<'a>(
        &'a self,
        job: &'a TranslateJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        let behaviour = lock(&self.behaviour).clone();
        Box::pin(async move {
            if let Behaviour::Create(error) = behaviour {
                return Err(error);
            }
            let mut jobs = lock(&self.jobs);
            jobs.push(job.clone());
            let id = Uuid::now_v7();
            lock(&self.ids).insert(id, jobs.len() - 1);
            Ok(id)
        })
    }

    fn job_result<'a>(&'a self, job_id: Uuid) -> BoxFuture<'a, Result<JobState, AiMediaError>> {
        let behaviour = lock(&self.behaviour).clone();
        *lock(&self.polls) += 1;
        let job = lock(&self.ids)
            .get(&job_id)
            .and_then(|at| lock(&self.jobs).get(*at).cloned());
        Box::pin(async move {
            let Some(job) = job else {
                return Ok(JobState::Failed);
            };
            match behaviour {
                Behaviour::Pending => Ok(JobState::Pending),
                Behaviour::Failed => Ok(JobState::Failed),
                Behaviour::Empty => Ok(JobState::Done(Vec::new())),
                Behaviour::Result(error) | Behaviour::Create(error) => Err(error),
                Behaviour::Translate | Behaviour::Skip(_) => {
                    let skipped = match behaviour {
                        Behaviour::Skip(ids) => ids,
                        _ => Vec::new(),
                    };
                    Ok(JobState::Done(
                        job.sentences
                            .iter()
                            .filter(|sentence| !skipped.contains(&sentence.id))
                            .map(|sentence| Translated {
                                id: sentence.id,
                                vi: job.lang.wants_vi().then(|| format!("VI:{}", sentence.text)),
                                en: job.lang.wants_en().then(|| format!("EN:{}", sentence.text)),
                            })
                            .collect(),
                    ))
                }
            }
        })
    }
}
