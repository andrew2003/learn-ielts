//! A scripted `ai-media` for tests: it answers each job the way the script says and remembers
//! what it was asked. The same idempotency key gives the same job id, like the real service.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use futures_util::future::BoxFuture;
use uuid::Uuid;

use super::{AiMedia, ClientError, JobResult, NewJob};

/// How the fake job ends.
#[derive(Debug, Clone, PartialEq)]
pub enum Scripted {
    Done(JobResult),
    Failed {
        code: String,
        retryable: bool,
    },
    /// Never ends: no event comes.
    Hang,
}

type Responder = dyn Fn(&NewJob) -> Scripted + Send + Sync;

#[derive(Default)]
struct State {
    by_key: BTreeMap<Uuid, Uuid>,
    jobs: BTreeMap<Uuid, (NewJob, Scripted)>,
    order: Vec<Uuid>,
    asks: Vec<Uuid>,
    refuse: Option<ClientError>,
}

pub struct ScriptedAiMedia {
    state: Mutex<State>,
    respond: Box<Responder>,
}

impl ScriptedAiMedia {
    pub fn new(respond: impl Fn(&NewJob) -> Scripted + Send + Sync + 'static) -> Self {
        Self {
            state: Mutex::new(State::default()),
            respond: Box::new(respond),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Makes every following `create_job` fail with `error`; `None` stops that.
    pub fn refuse_with(&self, error: Option<ClientError>) {
        self.lock().refuse = error;
    }

    /// The jobs created so far, in order, with their ids.
    pub fn created(&self) -> Vec<(Uuid, NewJob)> {
        let state = self.lock();
        state
            .order
            .iter()
            .filter_map(|id| state.jobs.get(id).map(|(job, _)| (*id, job.clone())))
            .collect()
    }

    /// The idempotency key of every `create_job` call, repeated asks included.
    pub fn asked_keys(&self) -> Vec<Uuid> {
        self.lock().asks.clone()
    }

    /// Changes how a job ends, for a job that was made to hang and is finished later.
    pub fn set_outcome(&self, job_id: Uuid, outcome: Scripted) {
        if let Some((_, current)) = self.lock().jobs.get_mut(&job_id) {
            *current = outcome;
        }
    }

    pub fn outcome_of(&self, job_id: Uuid) -> Option<Scripted> {
        self.lock().jobs.get(&job_id).map(|(_, out)| out.clone())
    }
}

impl AiMedia for ScriptedAiMedia {
    fn create_job<'a>(&'a self, job: &'a NewJob) -> BoxFuture<'a, Result<Uuid, ClientError>> {
        Box::pin(async move {
            let mut state = self.lock();
            if let Some(error) = state.refuse {
                return Err(error);
            }
            state.asks.push(job.idempotency_key);
            if let Some(id) = state.by_key.get(&job.idempotency_key) {
                return Ok(*id);
            }
            let id = Uuid::now_v7();
            let outcome = (self.respond)(job);
            state.by_key.insert(job.idempotency_key, id);
            state.jobs.insert(id, (job.clone(), outcome));
            state.order.push(id);
            Ok(id)
        })
    }

    fn result<'a>(
        &'a self,
        job_id: Uuid,
        _import_id: Uuid,
    ) -> BoxFuture<'a, Result<JobResult, ClientError>> {
        Box::pin(async move {
            match self.lock().jobs.get(&job_id) {
                Some((_, Scripted::Done(result))) => Ok(result.clone()),
                Some(_) => Err(ClientError::Retryable),
                None => Err(ClientError::Permanent),
            }
        })
    }
}
