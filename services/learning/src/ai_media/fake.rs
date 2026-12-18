//! A scripted `ai-media` for tests: it answers the way the test says and remembers the jobs it
//! was asked to make.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use futures_util::future::BoxFuture;
use tokio::sync::Semaphore;
use uuid::Uuid;

use serde_json::Value;

use super::{
    AiMedia, AiMediaError, CheckState, Checked, CollocationJob, ComposeJob, FeedbackState, FillJob,
    FillState, Filled, FoundPhrase, GrammarFeedbackJob, JobState, LessonState, PhraseState,
    SentenceCheckJob, Speech, SpeechJob, TranslateJob, Translated,
};
use crate::grammar::feedback::Output as FeedbackOutput;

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

/// What the next collocation jobs do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhraseBehaviour {
    /// Never done.
    Pending,
    Failed,
    /// Done with these items.
    Done(Vec<FoundPhrase>),
    /// The job cannot be made.
    Create(AiMediaError),
}

/// What the next sentence checks do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckBehaviour {
    /// Never done.
    Pending,
    Failed,
    /// Done with this answer.
    Done(Checked),
    /// Done, but the model gave no usable answer.
    Empty,
    /// The job cannot be made.
    Create(AiMediaError),
}

/// What the next grammar feedback jobs do.
#[derive(Debug, Clone, PartialEq)]
pub enum FeedbackBehaviour {
    /// Never done.
    Pending,
    Failed,
    /// Done with this output.
    Done(FeedbackOutput),
    /// Done, but the model gave no usable answer.
    Empty,
    /// The job cannot be made.
    Create(AiMediaError),
    /// The job is made but its result cannot be read.
    Result(AiMediaError),
}

/// What the next requests for the sound of a word do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechBehaviour {
    /// A job makes it; the same id is answered for the same text and accent.
    Pending,
    /// The sound exists, the same id for the same learner, text and accent.
    Ready,
    /// It exists, spoken by another voice.
    Fallback,
    Unusable,
    Error(AiMediaError),
}

pub struct FakeAiMedia {
    feedback_behaviour: Mutex<FeedbackBehaviour>,
    feedback_gate: Mutex<Option<Arc<Semaphore>>>,
    feedback_waiting: AtomicUsize,
    feedback_jobs: Mutex<Vec<GrammarFeedbackJob>>,
    feedback_ids: Mutex<BTreeMap<Uuid, usize>>,
    check_behaviour: Mutex<CheckBehaviour>,
    check_jobs: Mutex<Vec<SentenceCheckJob>>,
    check_ids: Mutex<BTreeMap<Uuid, usize>>,
    phrase_behaviour: Mutex<PhraseBehaviour>,
    collocation_jobs: Mutex<Vec<CollocationJob>>,
    collocation_ids: Mutex<BTreeMap<Uuid, usize>>,
    speech_behaviour: Mutex<SpeechBehaviour>,
    speech_jobs: Mutex<Vec<SpeechJob>>,
    speech_ids: Mutex<HashMap<(Uuid, String, &'static str), Uuid>>,
    link_error: Mutex<Option<AiMediaError>>,
    link_calls: Mutex<Vec<(Uuid, Vec<Uuid>)>>,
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
            feedback_behaviour: Mutex::new(FeedbackBehaviour::Pending),
            feedback_gate: Mutex::new(None),
            feedback_waiting: AtomicUsize::new(0),
            feedback_jobs: Mutex::new(Vec::new()),
            feedback_ids: Mutex::new(BTreeMap::new()),
            check_behaviour: Mutex::new(CheckBehaviour::Pending),
            check_jobs: Mutex::new(Vec::new()),
            check_ids: Mutex::new(BTreeMap::new()),
            phrase_behaviour: Mutex::new(PhraseBehaviour::Pending),
            collocation_jobs: Mutex::new(Vec::new()),
            collocation_ids: Mutex::new(BTreeMap::new()),
            speech_behaviour: Mutex::new(SpeechBehaviour::Pending),
            speech_jobs: Mutex::new(Vec::new()),
            speech_ids: Mutex::new(HashMap::new()),
            link_error: Mutex::new(None),
            link_calls: Mutex::new(Vec::new()),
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

    pub fn behave_feedback(&self, behaviour: FeedbackBehaviour) {
        *lock(&self.feedback_behaviour) = behaviour;
    }

    /// From now on every grammar feedback call waits (like an `ai-media` that does not answer)
    /// until [`Self::release_feedback`].
    pub fn hold_feedback(&self) {
        *lock(&self.feedback_gate) = Some(Arc::new(Semaphore::new(0)));
    }

    /// Lets every waiting and later grammar feedback call answer.
    pub fn release_feedback(&self) {
        if let Some(gate) = lock(&self.feedback_gate).take() {
            gate.close();
        }
    }

    /// How many grammar feedback calls have started waiting at the gate so far.
    pub fn feedback_waiting(&self) -> usize {
        self.feedback_waiting.load(Ordering::SeqCst)
    }

    async fn feedback_gate(&self) {
        let gate = lock(&self.feedback_gate).clone();
        if let Some(gate) = gate {
            self.feedback_waiting.fetch_add(1, Ordering::SeqCst);
            // A closed gate is the release; the error carries nothing else.
            let _released = gate.acquire().await;
        }
    }

    /// Every grammar feedback job made so far.
    pub fn feedback_jobs(&self) -> Vec<GrammarFeedbackJob> {
        lock(&self.feedback_jobs).clone()
    }

    pub fn behave_phrases(&self, behaviour: PhraseBehaviour) {
        *lock(&self.phrase_behaviour) = behaviour;
    }

    /// Every collocation job made so far.
    pub fn collocation_jobs(&self) -> Vec<CollocationJob> {
        lock(&self.collocation_jobs).clone()
    }

    pub fn behave_check(&self, behaviour: CheckBehaviour) {
        *lock(&self.check_behaviour) = behaviour;
    }

    /// Every sentence check made so far.
    pub fn check_jobs(&self) -> Vec<SentenceCheckJob> {
        lock(&self.check_jobs).clone()
    }

    pub fn behave_speech(&self, behaviour: SpeechBehaviour) {
        *lock(&self.speech_behaviour) = behaviour;
    }

    /// Every following request for links answers `error`; `None` answers them again.
    pub fn fail_links(&self, error: Option<AiMediaError>) {
        *lock(&self.link_error) = error;
    }

    /// Every request for the sound of a word so far.
    pub fn speech_jobs(&self) -> Vec<SpeechJob> {
        lock(&self.speech_jobs).clone()
    }

    /// `(user_id, audio_ids)` of every request for links so far.
    pub fn link_calls(&self) -> Vec<(Uuid, Vec<Uuid>)> {
        lock(&self.link_calls).clone()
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

    fn create_collocations<'a>(
        &'a self,
        job: &'a CollocationJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        let behaviour = lock(&self.phrase_behaviour).clone();
        Box::pin(async move {
            if let PhraseBehaviour::Create(error) = behaviour {
                return Err(error);
            }
            let mut jobs = lock(&self.collocation_jobs);
            jobs.push(job.clone());
            let id = Uuid::now_v7();
            lock(&self.collocation_ids).insert(id, jobs.len() - 1);
            Ok(id)
        })
    }

    fn collocations_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<PhraseState, AiMediaError>> {
        let behaviour = lock(&self.phrase_behaviour).clone();
        *lock(&self.polls) += 1;
        let known = lock(&self.collocation_ids).contains_key(&job_id);
        Box::pin(async move {
            if !known {
                return Ok(PhraseState::Failed);
            }
            match behaviour {
                PhraseBehaviour::Pending | PhraseBehaviour::Create(_) => Ok(PhraseState::Pending),
                PhraseBehaviour::Failed => Ok(PhraseState::Failed),
                PhraseBehaviour::Done(items) => Ok(PhraseState::Done(items)),
            }
        })
    }

    fn create_sentence_check<'a>(
        &'a self,
        job: &'a SentenceCheckJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        let behaviour = lock(&self.check_behaviour).clone();
        Box::pin(async move {
            if let CheckBehaviour::Create(error) = behaviour {
                return Err(error);
            }
            let mut jobs = lock(&self.check_jobs);
            jobs.push(job.clone());
            let id = Uuid::now_v7();
            lock(&self.check_ids).insert(id, jobs.len() - 1);
            Ok(id)
        })
    }

    fn sentence_check_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<CheckState, AiMediaError>> {
        let behaviour = lock(&self.check_behaviour).clone();
        *lock(&self.polls) += 1;
        let known = lock(&self.check_ids).contains_key(&job_id);
        Box::pin(async move {
            if !known {
                return Ok(CheckState::Failed);
            }
            match behaviour {
                CheckBehaviour::Pending | CheckBehaviour::Create(_) => Ok(CheckState::Pending),
                CheckBehaviour::Failed => Ok(CheckState::Failed),
                CheckBehaviour::Done(said) => Ok(CheckState::Done(Some(said))),
                CheckBehaviour::Empty => Ok(CheckState::Done(None)),
            }
        })
    }

    fn create_grammar_feedback<'a>(
        &'a self,
        job: &'a GrammarFeedbackJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async move {
            self.feedback_gate().await;
            let behaviour = lock(&self.feedback_behaviour).clone();
            if let FeedbackBehaviour::Create(error) = behaviour {
                return Err(error);
            }
            let mut jobs = lock(&self.feedback_jobs);
            jobs.push(job.clone());
            let id = Uuid::now_v7();
            lock(&self.feedback_ids).insert(id, jobs.len() - 1);
            Ok(id)
        })
    }

    fn grammar_feedback_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<FeedbackState, AiMediaError>> {
        *lock(&self.polls) += 1;
        Box::pin(async move {
            self.feedback_gate().await;
            let behaviour = lock(&self.feedback_behaviour).clone();
            let known = lock(&self.feedback_ids).contains_key(&job_id);
            if !known {
                return Ok(FeedbackState::Failed);
            }
            match behaviour {
                FeedbackBehaviour::Pending | FeedbackBehaviour::Create(_) => {
                    Ok(FeedbackState::Pending)
                }
                FeedbackBehaviour::Failed => Ok(FeedbackState::Failed),
                FeedbackBehaviour::Empty => Ok(FeedbackState::Done(None)),
                FeedbackBehaviour::Done(output) => Ok(FeedbackState::Done(Some(output))),
                FeedbackBehaviour::Result(error) => Err(error),
            }
        })
    }

    fn speak<'a>(&'a self, job: &'a SpeechJob) -> BoxFuture<'a, Result<Speech, AiMediaError>> {
        let behaviour = *lock(&self.speech_behaviour);
        lock(&self.speech_jobs).push(job.clone());
        let id = *lock(&self.speech_ids)
            .entry((job.user_id, job.text.clone(), job.accent.as_str()))
            .or_insert_with(Uuid::now_v7);
        Box::pin(async move {
            match behaviour {
                SpeechBehaviour::Pending => Ok(Speech::Pending { job_id: id }),
                SpeechBehaviour::Ready | SpeechBehaviour::Fallback => Ok(Speech::Ready {
                    audio_id: id,
                    fallback: behaviour == SpeechBehaviour::Fallback,
                }),
                SpeechBehaviour::Unusable => Ok(Speech::Unusable),
                SpeechBehaviour::Error(error) => Err(error),
            }
        })
    }

    fn audio_links<'a>(
        &'a self,
        user_id: Uuid,
        audio_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>, AiMediaError>> {
        lock(&self.link_calls).push((user_id, audio_ids.to_vec()));
        let error = *lock(&self.link_error);
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(audio_ids
                    .iter()
                    .map(|id| (*id, format!("https://media.test/{id}")))
                    .collect()),
            }
        })
    }
}
