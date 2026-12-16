//! A scripted `ai-media` for tests: it answers the way the test says and remembers the jobs it
//! was asked to make.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use futures_util::future::BoxFuture;
use uuid::Uuid;

use serde_json::Value;

use super::{
    AiMedia, AiMediaError, ComposeJob, FillJob, FillState, Filled, JobState, LessonState,
    TranslateJob, Translated,
};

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

/// What the next compose jobs do.
#[derive(Debug, Clone, PartialEq)]
pub enum ComposeBehaviour {
    /// Never done.
    Pending,
    Failed,
    /// Done with this lesson.
    Lesson(Value),
    /// Done, but the model gave no usable lesson.
    Empty,
    /// The job cannot be made.
    Create(AiMediaError),
    /// The job is made but its result cannot be read.
    Result(AiMediaError),
}

/// What the next fill jobs do.
#[derive(Debug, Clone, PartialEq)]
pub enum FillBehaviour {
    /// Never done.
    Pending,
    Failed,
    /// Done with this answer.
    Done(Filled),
    /// Done, but the model gave no usable answer.
    Empty,
    /// The job cannot be made.
    Create(AiMediaError),
    /// The job is made but its result cannot be read.
    Result(AiMediaError),
}

pub struct FakeAiMedia {
    fill_behaviour: Mutex<FillBehaviour>,
    fill_jobs: Mutex<Vec<FillJob>>,
    fill_ids: Mutex<BTreeMap<Uuid, usize>>,
    compose_behaviour: Mutex<ComposeBehaviour>,
    compose_jobs: Mutex<Vec<ComposeJob>>,
    compose_ids: Mutex<BTreeMap<Uuid, usize>>,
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
            fill_behaviour: Mutex::new(FillBehaviour::Pending),
            fill_jobs: Mutex::new(Vec::new()),
            fill_ids: Mutex::new(BTreeMap::new()),
            compose_behaviour: Mutex::new(ComposeBehaviour::Pending),
            compose_jobs: Mutex::new(Vec::new()),
            compose_ids: Mutex::new(BTreeMap::new()),
            behaviour: Mutex::new(Behaviour::Translate),
            jobs: Mutex::new(Vec::new()),
            ids: Mutex::new(BTreeMap::new()),
            polls: Mutex::new(0),
        }
    }

    pub fn behave(&self, behaviour: Behaviour) {
        *lock(&self.behaviour) = behaviour;
    }

    pub fn behave_compose(&self, behaviour: ComposeBehaviour) {
        *lock(&self.compose_behaviour) = behaviour;
    }

    pub fn behave_fill(&self, behaviour: FillBehaviour) {
        *lock(&self.fill_behaviour) = behaviour;
    }

    /// Every fill job made so far.
    pub fn fill_jobs(&self) -> Vec<FillJob> {
        lock(&self.fill_jobs).clone()
    }

    /// Every compose job made so far.
    pub fn compose_jobs(&self) -> Vec<ComposeJob> {
        lock(&self.compose_jobs).clone()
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

    fn compose<'a>(&'a self, job: &'a ComposeJob) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        let behaviour = lock(&self.compose_behaviour).clone();
        Box::pin(async move {
            if let ComposeBehaviour::Create(error) = behaviour {
                return Err(error);
            }
            let mut jobs = lock(&self.compose_jobs);
            jobs.push(job.clone());
            let id = Uuid::now_v7();
            lock(&self.compose_ids).insert(id, jobs.len() - 1);
            Ok(id)
        })
    }

    fn lesson_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<LessonState, AiMediaError>> {
        let behaviour = lock(&self.compose_behaviour).clone();
        *lock(&self.polls) += 1;
        let known = lock(&self.compose_ids).contains_key(&job_id);
        Box::pin(async move {
            if !known {
                return Ok(LessonState::Failed);
            }
            match behaviour {
                ComposeBehaviour::Pending | ComposeBehaviour::Create(_) => Ok(LessonState::Pending),
                ComposeBehaviour::Failed => Ok(LessonState::Failed),
                ComposeBehaviour::Empty => Ok(LessonState::Done(None)),
                ComposeBehaviour::Lesson(lesson) => Ok(LessonState::Done(Some(lesson))),
                ComposeBehaviour::Result(error) => Err(error),
            }
        })
    }

    fn create_fill<'a>(&'a self, job: &'a FillJob) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        let behaviour = lock(&self.fill_behaviour).clone();
        Box::pin(async move {
            if let FillBehaviour::Create(error) = behaviour {
                return Err(error);
            }
            let mut jobs = lock(&self.fill_jobs);
            jobs.push(job.clone());
            let id = Uuid::now_v7();
            lock(&self.fill_ids).insert(id, jobs.len() - 1);
            Ok(id)
        })
    }

    fn fill_result<'a>(&'a self, job_id: Uuid) -> BoxFuture<'a, Result<FillState, AiMediaError>> {
        let behaviour = lock(&self.fill_behaviour).clone();
        *lock(&self.polls) += 1;
        let known = lock(&self.fill_ids).contains_key(&job_id);
        Box::pin(async move {
            if !known {
                return Ok(FillState::Failed);
            }
            match behaviour {
                FillBehaviour::Pending | FillBehaviour::Create(_) => Ok(FillState::Pending),
                FillBehaviour::Failed => Ok(FillState::Failed),
                FillBehaviour::Empty => Ok(FillState::Done(None)),
                FillBehaviour::Done(filled) => Ok(FillState::Done(Some(filled))),
                FillBehaviour::Result(error) => Err(error),
            }
        })
    }
}
