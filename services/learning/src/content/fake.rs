//! A scripted `content` for tests: it answers the way the test says and remembers what it was
//! asked.

use std::sync::{Mutex, MutexGuard};

use futures_util::future::BoxFuture;
use uuid::Uuid;

use serde_json::Value;
use time::OffsetDateTime;

use super::{
    AudioState, Candidate, Clip, Content, ContentError, KeywordSentence, KeywordSource,
    ListeningPart, SectionTranscript,
};

#[derive(Default)]
pub struct FakeContent {
    clips: Mutex<Option<Result<Vec<Clip>, ContentError>>>,
    clip_asks: Mutex<Vec<(Uuid, String, u32)>>,
    reply: Mutex<Option<Result<SectionTranscript, ContentError>>>,
    asked: Mutex<Vec<(Uuid, Uuid, bool)>>,
    lessons: Mutex<Vec<(Uuid, Candidate)>>,
    candidate_down: Mutex<bool>,
    create_down: Mutex<bool>,
    candidate_asks: Mutex<Vec<(Uuid, u8, u32)>>,
    stored: Mutex<Vec<(Uuid, Uuid, Value)>>,
    parts: Mutex<Vec<(Uuid, i32, ListeningPart)>>,
    sentences: Mutex<Vec<(Uuid, String)>>,
    lessons_down: Mutex<bool>,
    keyword_asks: Mutex<Vec<(Uuid, Uuid, i32)>>,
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
    pub fn answer(&self, reply: Result<SectionTranscript, ContentError>) {
        *lock(&self.reply) = Some(reply);
    }

    /// What every following clip search answers.
    pub fn answer_clips(&self, reply: Result<Vec<Clip>, ContentError>) {
        *lock(&self.clips) = Some(reply);
    }

    /// `(user_id, word, limit)` of every clip search.
    pub fn clip_asks(&self) -> Vec<(Uuid, String, u32)> {
        lock(&self.clip_asks).clone()
    }

    /// A lesson `user_id` can be offered.
    pub fn add_candidate(&self, user_id: Uuid, candidate: Candidate) {
        lock(&self.lessons).push((user_id, candidate));
    }

    /// A candidate of `level` made now.
    pub fn lesson(level: i32, title: &str, audio: AudioState) -> Candidate {
        Candidate {
            test_id: Uuid::now_v7(),
            section_id: Uuid::now_v7(),
            version_id: Uuid::now_v7(),
            title: title.to_owned(),
            level,
            topic: Some("education".to_owned()),
            accent: Some("british".to_owned()),
            audio,
            created_at: OffsetDateTime::now_utc(),
        }
    }

    /// Candidate and storing calls answer "unavailable" while this is set.
    pub fn candidates_down(&self, down: bool) {
        *lock(&self.candidate_down) = down;
    }

    pub fn create_down(&self, down: bool) {
        *lock(&self.create_down) = down;
    }

    /// `(user_id, level, limit)` of every `candidates` call.
    pub fn candidate_asks(&self) -> Vec<(Uuid, u8, u32)> {
        lock(&self.candidate_asks).clone()
    }

    /// `(user_id, job_id, lesson)` of every lesson stored (a repeat of a job is not added again).
    pub fn stored(&self) -> Vec<(Uuid, Uuid, Value)> {
        lock(&self.stored).clone()
    }

    /// A part `user_id` can hear.
    pub fn add_part(&self, user_id: Uuid, part: i32, lesson: ListeningPart) {
        lock(&self.parts).push((user_id, part, lesson));
    }

    /// The sentences the words of the section are picked from.
    pub fn set_sentences(&self, section_id: Uuid, texts: &[&str]) {
        let mut sentences = lock(&self.sentences);
        sentences.retain(|(section, _)| *section != section_id);
        sentences.extend(texts.iter().map(|text| (section_id, (*text).to_owned())));
    }

    /// The section is gone: it is not listed and has no sentences.
    pub fn withdraw(&self, section_id: Uuid) {
        lock(&self.parts).retain(|(_, _, lesson)| lesson.section_id != section_id);
    }

    /// The list of parts and the sentences answer "unavailable" while this is set.
    pub fn lessons_down(&self, down: bool) {
        *lock(&self.lessons_down) = down;
    }

    /// `(user_id, section_id, part)` of every keyword source call.
    pub fn keyword_asks(&self) -> Vec<(Uuid, Uuid, i32)> {
        lock(&self.keyword_asks).clone()
    }

    /// `(user_id, section_id, with_audio)` of every call so far.
    pub fn asked(&self) -> Vec<(Uuid, Uuid, bool)> {
        lock(&self.asked).clone()
    }
}

impl Content for FakeContent {
    fn section_transcript<'a>(
        &'a self,
        user_id: Uuid,
        section_id: Uuid,
        with_audio: bool,
    ) -> BoxFuture<'a, Result<SectionTranscript, ContentError>> {
        lock(&self.asked).push((user_id, section_id, with_audio));
        let reply = lock(&self.reply)
            .clone()
            .unwrap_or(Err(ContentError::Unavailable));
        Box::pin(async move { reply })
    }

    fn candidates<'a>(
        &'a self,
        user_id: Uuid,
        level: u8,
        limit: u32,
    ) -> BoxFuture<'a, Result<Vec<Candidate>, ContentError>> {
        lock(&self.candidate_asks).push((user_id, level, limit));
        let reply = if *lock(&self.candidate_down) {
            Err(ContentError::Unavailable)
        } else {
            Ok(lock(&self.lessons)
                .iter()
                .filter(|(owner, lesson)| *owner == user_id && lesson.level == i32::from(level))
                .map(|(_, lesson)| lesson.clone())
                .take(limit as usize)
                .collect())
        };
        Box::pin(async move { reply })
    }

    fn create_ai_section<'a>(
        &'a self,
        user_id: Uuid,
        job_id: Uuid,
        lesson: Value,
    ) -> BoxFuture<'a, Result<(), ContentError>> {
        let reply = if *lock(&self.create_down) {
            Err(ContentError::Unavailable)
        } else {
            let mut stored = lock(&self.stored);
            if !stored.iter().any(|(_, job, _)| *job == job_id) {
                let level = lesson
                    .get("level")
                    .and_then(Value::as_i64)
                    .and_then(|level| i32::try_from(level).ok())
                    .unwrap_or(1);
                let title = lesson
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("Lesson");
                lock(&self.lessons)
                    .push((user_id, Self::lesson(level, title, AudioState::Missing)));
                stored.push((user_id, job_id, lesson));
            }
            Ok(())
        };
        Box::pin(async move { reply })
    }

    fn word_clips<'a>(
        &'a self,
        user_id: Uuid,
        word: &'a str,
        limit: u32,
    ) -> BoxFuture<'a, Result<Vec<Clip>, ContentError>> {
        lock(&self.clip_asks).push((user_id, word.to_owned(), limit));
        let reply = lock(&self.clips)
            .clone()
            .unwrap_or(Err(ContentError::Unavailable));
        Box::pin(async move { reply })
    }

    fn listening_parts<'a>(
        &'a self,
        user_id: Uuid,
        part: i32,
    ) -> BoxFuture<'a, Result<Vec<ListeningPart>, ContentError>> {
        let reply = if *lock(&self.lessons_down) {
            Err(ContentError::Unavailable)
        } else {
            Ok(lock(&self.parts)
                .iter()
                .filter(|(owner, found, _)| *owner == user_id && *found == part)
                .map(|(_, _, lesson)| lesson.clone())
                .collect())
        };
        Box::pin(async move { reply })
    }

    fn keyword_source<'a>(
        &'a self,
        user_id: Uuid,
        section_id: Uuid,
        part: i32,
    ) -> BoxFuture<'a, Result<KeywordSource, ContentError>> {
        lock(&self.keyword_asks).push((user_id, section_id, part));
        let reply = if *lock(&self.lessons_down) {
            Err(ContentError::Unavailable)
        } else {
            lock(&self.parts)
                .iter()
                .find(|(owner, found, lesson)| {
                    *owner == user_id && *found == part && lesson.section_id == section_id
                })
                .map(|(_, _, lesson)| KeywordSource {
                    section_id,
                    version_id: lesson.version_id,
                    sentences: lock(&self.sentences)
                        .iter()
                        .filter(|(section, _)| *section == section_id)
                        .map(|(_, text)| KeywordSentence {
                            id: Uuid::now_v7(),
                            text: text.clone(),
                        })
                        .collect(),
                })
                .ok_or(ContentError::NotFound)
        };
        Box::pin(async move { reply })
    }
}
