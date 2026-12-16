//! What each step of an import needs from ai-media, and what it does with the answers.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use uuid::Uuid;

use super::db::{self, AskedStep, FileInfo, PageInfo, PageWrite};
use super::draft::listening_content;
use super::jobs::{Ended, Phase, Spec};
use super::merge::{self, Aligned, AlignedParts, SttPart};
use super::{Driver, DriverError, StepEnd};
use crate::ai_media::{ClientError, JobResult, ResultWarning};
use crate::domain::audio_names;
use crate::domain::canon::{hash_json, hex};
use crate::domain::flow::ImportKind;
use crate::domain::problems::blames_the_file;
use crate::domain::stt_transcript::{HeardWord, sentences_from_words};
use crate::domain::tree::{
    EMBED_YOUTUBE, Embed, SectionContent, Skill, Transcript, TranscriptSource,
};
use crate::store::Ctx;
use crate::store::imports::{CODE_NO_USABLE_FILE, FileProblem};
use crate::store::tree::{NewTest, SaveError, create_test, create_test_set, save_section_draft};

const KIND_SPLIT: &str = "import.page_split";
const KIND_ROLES: &str = "import.page_roles";
const KIND_DETECT: &str = "import.detect_tests";
const KIND_OCR: &str = "import.ocr";
const KIND_TRANSCRIPT: &str = "import.transcript";
const KIND_ALIGN: &str = "import.align";
const KIND_STT: &str = "stt.words";
pub const ROLES_PER_JOB: usize = 12;
pub const MAX_PAGES: usize = 120;
pub const MAX_QUESTION_PAGES: usize = 10;
pub const MAX_ANSWER_PAGES: usize = 4;
pub const MAX_TRANSCRIPT_PAGES: usize = 12;
pub const MAX_DETECT_PAGES: usize = 12;
/// A job input may hold 64 KiB; the rest of the body needs some room.
const MAX_ALIGN_INPUT_BYTES: usize = 60 * 1024;
const MAX_ALIGN_SENTENCES: usize = 600;
const TITLE_CHARS: usize = 80;
const DEFAULT_TITLE: &str = "Imported test";
const SOURCE_KIND: &str = "user_upload";
/// A words file may hold 8 MiB and 200 000 words, as ai-media writes it.
const MAX_WORDS_FILE_BYTES: usize = 8 * 1_048_576;
const MAX_WORDS: usize = 200_000;
/// A Word file cannot be read into pages yet.
const CODE_WORD_NOT_SUPPORTED: &str = "WORD_NOT_SUPPORTED_YET";
const NOTE_DRAFT_KEPT: &str = "DRAFT_KEPT";
/// The roles a page may have; anything else the model says becomes `other`.
const KNOWN_ROLES: [&str; 9] = [
    "cover",
    "insert",
    "listening_questions",
    "listening_answers",
    "listening_transcript",
    "reading",
    "writing",
    "speaking",
    "other",
];

macro_rules! early {
    ($expr:expr) => {
        match $expr {
            Ok(value) => value,
            Err(end) => return Ok(end),
        }
    };
}

type Early<T> = Result<T, StepEnd>;

fn failure_of(ended: &[Ended]) -> Option<StepEnd> {
    ended.iter().find_map(|end| {
        end.failure
            .as_ref()
            .map(|failure| StepEnd::fail(&failure.code, failure.retryable))
    })
}

/// The first failure of a step that read one job per file, with every file whose job failed for
/// a reason the file explains (not a provider that is down) named on its slot.
fn file_failure_of(files: &[&FileInfo], ended: &[Ended]) -> Option<StepEnd> {
    let first = ended.iter().find_map(|end| end.failure.as_ref())?;
    let problems = files
        .iter()
        .zip(ended)
        .filter_map(|(file, end)| {
            let failure = end
                .failure
                .as_ref()
                .filter(|failure| blames_the_file(&failure.code, failure.retryable))?;
            Some(FileProblem {
                file_id: file.id,
                code: failure.code.clone(),
                part: None,
                page: failure.page,
            })
        })
        .collect();
    Some(StepEnd::fail_with(&first.code, first.retryable, problems))
}

/// The output of a result whose shape the model got right, with its warnings.
fn shaped(result: JobResult, schema: &str) -> Early<(Value, Vec<ResultWarning>)> {
    match result.output {
        Some(output) if result.schema == schema => Ok((output, result.warnings)),
        _ => Err(StepEnd::fail("NEEDS_CHECK", true)),
    }
}

fn done(result: Value, warnings: i32) -> StepEnd {
    StepEnd::Done {
        output_hash: hash_json(&result),
        result,
        warnings,
        problems: Vec::new(),
    }
}

fn image_refs(pages: &[(usize, &PageInfo)]) -> Vec<Value> {
    pages
        .iter()
        .map(|(seq, page)| json!({"pdf_page": seq, "image_key": page.image_key()}))
        .collect()
}

fn numbered(pages: &[PageInfo]) -> Vec<(usize, &PageInfo)> {
    pages.iter().enumerate().map(|(i, p)| (i + 1, p)).collect()
}

fn with_role<'a>(pages: &[(usize, &'a PageInfo)], role: &str) -> Vec<(usize, &'a PageInfo)> {
    pages
        .iter()
        .filter(|(_, page)| page.role.as_deref() == Some(role))
        .copied()
        .collect()
}

/// How many pages are only kept as originals, by skill. A skill with no page is not listed.
fn originals_of(pages: &[PageInfo]) -> BTreeMap<&'static str, usize> {
    ["reading", "writing", "speaking"]
        .into_iter()
        .filter_map(|skill| {
            let count = pages
                .iter()
                .filter(|page| page.role.as_deref() == Some(skill))
                .count();
            (count > 0).then_some((skill, count))
        })
        .collect()
}

fn title_of(name: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem).trim();
    let cut: String = stem.chars().take(TITLE_CHARS).collect();
    if cut.is_empty() {
        DEFAULT_TITLE.to_owned()
    } else {
        cut
    }
}

/// What reading the words file of a part came to.
enum Heard {
    Words(Vec<HeardWord>),
    /// The file store did not answer: try again later.
    Unavailable,
    /// The file is missing, too big or not what the speech engine writes.
    Unusable,
}

fn parse_words(bytes: &[u8]) -> Option<Vec<HeardWord>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let items = value["words"].as_array()?;
    if items.len() > MAX_WORDS {
        return None;
    }
    items
        .iter()
        .map(|item| {
            Some(HeardWord {
                text: item["text"].as_str()?.to_owned(),
                start_ms: item["start_ms"].as_i64()?,
                end_ms: item["end_ms"].as_i64()?,
                confidence: serde_json::from_value::<f32>(item["confidence"].clone()).ok()?,
            })
        })
        .collect()
}

enum Saved {
    Written { revision: i32, questions: usize },
    Kept { revision: i32 },
}

impl Driver {
    async fn heard_words(&self, key: &str) -> Heard {
        let Some(objects) = &self.objects else {
            return Heard::Unusable;
        };
        match objects.read_head(key, MAX_WORDS_FILE_BYTES + 1).await {
            Ok(bytes) if bytes.len() > MAX_WORDS_FILE_BYTES => Heard::Unusable,
            Ok(bytes) => parse_words(&bytes).map_or(Heard::Unusable, Heard::Words),
            Err(crate::store::objects::ObjectError::NoSuchKey) => Heard::Unusable,
            Err(_) => Heard::Unavailable,
        }
    }

    async fn fetch(
        &self,
        step: &AskedStep,
        job_id: Option<Uuid>,
    ) -> Result<Early<JobResult>, DriverError> {
        let Some(job_id) = job_id else {
            return Ok(Err(StepEnd::fail("INTERNAL", true)));
        };
        Ok(match self.client.result(job_id, step.import_id).await {
            Ok(result) => Ok(result),
            Err(ClientError::Retryable) => Err(StepEnd::Wait),
            Err(ClientError::Permanent) => Err(StepEnd::fail("INTERNAL", false)),
        })
    }

    pub(super) async fn checked(&self, step: &AskedStep) -> Result<StepEnd, DriverError> {
        let files = db::files(&self.pool, step.import_id).await?;
        let infected: Vec<FileProblem> = files
            .iter()
            .filter(|file| file.scan_state == "infected")
            .map(|file| FileProblem {
                file_id: file.id,
                code: "FILE_INFECTED".to_owned(),
                part: None,
                page: None,
            })
            .collect();
        if !infected.is_empty() {
            return Ok(StepEnd::fail_with("FILE_REJECTED", false, infected));
        }
        if files.is_empty()
            && db::rejected_files(&self.pool, step.import_id)
                .await?
                .is_empty()
        {
            return Ok(StepEnd::fail("FILE_REJECTED", false));
        }
        let ids: Vec<Uuid> = files.iter().map(|file| file.id).collect();
        let words: Vec<&FileInfo> = files.iter().filter(|file| file.kind == "word").collect();
        let readable = files
            .iter()
            .any(|file| matches!(file.kind.as_str(), "pdf" | "image"));
        if !words.is_empty() && !readable {
            return Ok(StepEnd::fail(CODE_WORD_NOT_SUPPORTED, false));
        }
        let mut result = json!({"files": files.len(), "ids": ids});
        if let (false, Some(map)) = (words.is_empty(), result.as_object_mut()) {
            let skipped: Vec<Value> = words
                .iter()
                .map(|file| json!({"file_id": file.id, "code": CODE_WORD_NOT_SUPPORTED}))
                .collect();
            map.insert("skipped".to_owned(), Value::Array(skipped));
        }
        Ok(done(result, i32::try_from(words.len()).unwrap_or(i32::MAX)))
    }

    pub(super) async fn paged(&self, step: &AskedStep) -> Result<StepEnd, DriverError> {
        let files = db::files(&self.pool, step.import_id).await?;
        let pdfs: Vec<&FileInfo> = files
            .iter()
            .filter(|file| matches!(file.kind.as_str(), "pdf" | "image"))
            .collect();
        if pdfs.is_empty() {
            let left_out = db::rejected_files(&self.pool, step.import_id).await?;
            if left_out
                .iter()
                .any(|file| matches!(file.kind.as_str(), "pdf" | "image"))
            {
                return Ok(StepEnd::fail(CODE_NO_USABLE_FILE, false));
            }
        }
        let specs: Vec<Spec> = pdfs
            .iter()
            .map(|file| Spec {
                scope: file.id.to_string(),
                kind: KIND_SPLIT,
                input: json!({
                    "import_id": step.import_id,
                    "file_id": file.id,
                    "source_key": file.storage_key,
                }),
            })
            .collect();
        let ended = match self.run_phase(step, "split", &specs).await? {
            Phase::Waiting => return Ok(StepEnd::Wait),
            Phase::Finished(ended) => ended,
        };
        for (file, end) in pdfs.iter().zip(&ended) {
            if end
                .failure
                .as_ref()
                .is_some_and(|f| f.code == "FILE_INFECTED")
            {
                db::set_scan_state(&self.pool, step.owner_id, file.id, "infected", None).await?;
            }
        }
        if let Some(end) = file_failure_of(&pdfs, &ended) {
            return Ok(end);
        }
        let mut total = 0usize;
        let mut layout: Vec<Value> = Vec::new();
        let mut infected: Vec<FileProblem> = Vec::new();
        let now = self.clock.now();
        for (file, end) in pdfs.iter().zip(&ended) {
            let result = early!(self.fetch(step, end.job_id).await?);
            let (output, _) = early!(shaped(result, "page_split@1"));
            let state = output["scan"]["state"]
                .as_str()
                .unwrap_or("unscanned")
                .to_owned();
            let state = if matches!(state.as_str(), "clean" | "infected") {
                state
            } else {
                "unscanned".to_owned()
            };
            if state == "infected" {
                infected.push(FileProblem {
                    file_id: file.id,
                    code: "FILE_INFECTED".to_owned(),
                    part: None,
                    page: None,
                });
            }
            let pages = output["pages"].as_array().cloned().unwrap_or_default();
            let prefix = format!("imports/{}/{}/{}/", step.owner_id, step.import_id, file.id);
            let mut keys: Vec<(String, Option<String>)> = Vec::with_capacity(pages.len());
            for page in &pages {
                let n = page["n"].as_i64().unwrap_or(0);
                let qr = page["qr"].as_array().is_some_and(|boxes| !boxes.is_empty());
                keys.push((
                    format!("{prefix}p{n:03}.jpg"),
                    qr.then(|| format!("{prefix}p{n:03}c.png")),
                ));
            }
            let printed: Vec<Option<String>> = pages
                .iter()
                .map(|page| {
                    (page["number_source"].as_str() != Some("none"))
                        .then(|| page["printed"].as_str().map(str::to_owned))
                        .flatten()
                })
                .collect();
            let writes: Vec<PageWrite<'_>> = pages
                .iter()
                .zip(&keys)
                .zip(&printed)
                .map(|((page, (key, clean)), printed)| PageWrite {
                    id: self.ids.next_id(),
                    import_id: step.import_id,
                    file_id: file.id,
                    pdf_page: i32::try_from(page["n"].as_i64().unwrap_or(0)).unwrap_or(0),
                    printed_number: printed.as_deref(),
                    rotation: i32::try_from(page["rotation"].as_i64().unwrap_or(0)).unwrap_or(0),
                    storage_key: key,
                    clean_key: clean.as_deref(),
                    rotation_unsure: page["rotation_unsure"].as_bool().unwrap_or(false),
                    now,
                })
                .collect();
            let mut tx = self.pool.begin().await?;
            db::write_pages(&mut tx, step.import_id, file.id, &writes).await?;
            tx.commit().await?;
            let counted = i32::try_from(pages.len()).ok();
            db::set_scan_state(&self.pool, step.owner_id, file.id, &state, counted).await?;
            total += pages.len();
            layout.push(json!({
                "file": file.id,
                "pages": writes.iter().map(|w| json!([w.pdf_page, w.printed_number, w.rotation, w.clean_key.is_some()])).collect::<Vec<_>>(),
            }));
        }
        if !infected.is_empty() {
            return Ok(StepEnd::fail_with("FILE_INFECTED", false, infected));
        }
        Ok(StepEnd::Done {
            result: json!({"files": pdfs.len(), "pages": total}),
            output_hash: hash_json(&json!(layout)),
            warnings: 0,
            problems: Vec::new(),
        })
    }

    pub(super) async fn tests_detected(&self, step: &AskedStep) -> Result<StepEnd, DriverError> {
        let pages = db::pages(&self.pool, step.import_id).await?;
        let all = numbered(&pages);
        let first: Vec<(usize, &PageInfo)> = all.iter().take(MAX_DETECT_PAGES).copied().collect();
        if first.is_empty() {
            return Ok(StepEnd::fail("NO_QUESTION_PAGES", false));
        }
        let page_map: Vec<Value> = all
            .iter()
            .filter_map(|(seq, page)| {
                page.printed_number
                    .as_ref()
                    .map(|printed| json!({"pdf_page": seq, "printed_number": printed}))
            })
            .take(600)
            .collect();
        let spec = Spec {
            scope: String::new(),
            kind: KIND_DETECT,
            input: json!({
                "import_id": step.import_id,
                "pages": image_refs(&first),
                "page_map": page_map,
            }),
        };
        let ended = match self.run_phase(step, "detect", &[spec]).await? {
            Phase::Waiting => return Ok(StepEnd::Wait),
            Phase::Finished(ended) => ended,
        };
        if let Some(end) = failure_of(&ended) {
            return Ok(end);
        }
        let result = early!(self.fetch(step, ended[0].job_id).await?);
        let (output, _) = early!(shaped(result, "book_tests@1"));
        let files = db::files(&self.pool, step.import_id).await?;
        let names: Vec<&str> = files
            .iter()
            .filter(|file| file.kind == "audio")
            .map(|file| file.original_name.as_str())
            .collect();
        let matched: Vec<i32> = audio_names::suggest(&names, &[])
            .into_iter()
            .flatten()
            .map(|(test, _)| test)
            .collect();
        let tests: Vec<Value> = output["tests"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|test| {
                let n = test["n"].as_i64().unwrap_or(0);
                let pdf_page = test["pdf_page"].as_i64();
                json!({
                    "n": n,
                    "printed_page": test["printed_page"].as_i64().or(pdf_page).unwrap_or(0),
                    "pdf_page": pdf_page,
                    "skills": test["skills"],
                    "audio_matched": matched.iter().any(|m| i64::from(*m) == n),
                })
            })
            .collect();
        Ok(done(json!({"title": output["title"], "tests": tests}), 0))
    }

    pub(super) async fn recognized(&self, step: &AskedStep) -> Result<StepEnd, DriverError> {
        if step.kind != ImportKind::Test {
            return Ok(StepEnd::fail("BOOK_FLOW_PENDING", false));
        }
        let mut pages = db::pages(&self.pool, step.import_id).await?;
        if pages.is_empty() {
            return Ok(StepEnd::fail("NO_QUESTION_PAGES", false));
        }
        if pages.len() > MAX_PAGES {
            return Ok(StepEnd::fail("TOO_MANY_PAGES", false));
        }
        if pages.iter().any(|page| page.role.is_none()) {
            early!(self.read_roles(step, &pages).await?);
            pages = db::pages(&self.pool, step.import_id).await?;
        }
        let all = numbered(&pages);
        let questions = with_role(&all, "listening_questions");
        let answers = with_role(&all, "listening_answers");
        if questions.is_empty() {
            return Ok(StepEnd::fail("NO_QUESTION_PAGES", false));
        }
        if questions.len() > MAX_QUESTION_PAGES || answers.len() > MAX_ANSWER_PAGES {
            return Ok(StepEnd::fail("TOO_MANY_PAGES", false));
        }
        let spec = Spec {
            scope: String::new(),
            kind: KIND_OCR,
            input: json!({
                "import_id": step.import_id,
                "skill": "listening",
                "question_pages": image_refs(&questions),
                "answer_pages": image_refs(&answers),
            }),
        };
        let ended = match self.run_phase(step, "ocr", &[spec]).await? {
            Phase::Waiting => return Ok(StepEnd::Wait),
            Phase::Finished(ended) => ended,
        };
        if let Some(end) = failure_of(&ended) {
            return Ok(end);
        }
        let result = early!(self.fetch(step, ended[0].job_id).await?);
        let (output, warnings) = early!(shaped(result, "listening_section@1"));
        let mut new_id = || self.ids.next_id();
        let content = listening_content(&output, &warnings, &mut new_id);
        let files = db::files(&self.pool, step.import_id).await?;
        let title = files.iter().find(|file| file.kind == "pdf").map_or_else(
            || DEFAULT_TITLE.to_owned(),
            |file| title_of(&file.original_name),
        );
        let saved = match self.save_draft(step, &title, &content).await? {
            Ok(saved) => saved,
            Err(end) => return Ok(end),
        };
        let (revision, questions_n, kept) = match saved {
            Saved::Written {
                revision,
                questions,
            } => (revision, questions, false),
            Saved::Kept { revision } => (revision, 0, true),
        };
        let mut result = json!({
            "pages": pages.len(),
            "questions": questions_n,
            "groups": content.groups.len(),
        });
        if kept {
            result["note"] = json!(NOTE_DRAFT_KEPT);
        }
        let originals = originals_of(&pages);
        if !originals.is_empty() {
            result["originals"] = json!(originals);
        }
        let output_hash = hash_json(&json!({
            "ocr": hex(&hash_json(&output)),
            "revision": revision,
            "kept": kept,
        }));
        Ok(StepEnd::Done {
            result,
            output_hash,
            warnings: i32::from(kept),
            problems: Vec::new(),
        })
    }

    /// Asks which role each page has and saves the answers on the pages.
    async fn read_roles(
        &self,
        step: &AskedStep,
        pages: &[PageInfo],
    ) -> Result<Early<()>, DriverError> {
        let all = numbered(pages);
        let specs: Vec<Spec> = all
            .chunks(ROLES_PER_JOB)
            .enumerate()
            .map(|(index, chunk)| Spec {
                scope: format!("{index:03}"),
                kind: KIND_ROLES,
                input: json!({"import_id": step.import_id, "pages": image_refs(chunk)}),
            })
            .collect();
        let ended = match self.run_phase(step, "roles", &specs).await? {
            Phase::Waiting => return Ok(Err(StepEnd::Wait)),
            Phase::Finished(ended) => ended,
        };
        if let Some(end) = failure_of(&ended) {
            return Ok(Err(end));
        }
        let mut roles: BTreeMap<usize, String> = BTreeMap::new();
        for end in &ended {
            let result = match self.fetch(step, end.job_id).await? {
                Ok(result) => result,
                Err(end) => return Ok(Err(end)),
            };
            let (output, _) = match shaped(result, "page_roles@1") {
                Ok(shaped) => shaped,
                Err(end) => return Ok(Err(end)),
            };
            for entry in output["pages"].as_array().into_iter().flatten() {
                if let (Some(seq), Some(role)) =
                    (entry["pdf_page"].as_u64(), entry["role"].as_str())
                {
                    roles.insert(usize::try_from(seq).unwrap_or(0), role.to_owned());
                }
            }
        }
        for (seq, page) in &all {
            let role = roles
                .get(seq)
                .map(String::as_str)
                .filter(|role| KNOWN_ROLES.contains(role))
                .unwrap_or("other");
            db::set_role(
                &self.pool,
                step.import_id,
                page.file_id,
                page.pdf_page,
                role,
            )
            .await?;
        }
        Ok(Ok(()))
    }

    async fn save_draft(
        &self,
        step: &AskedStep,
        title: &str,
        content: &SectionContent,
    ) -> Result<Early<Saved>, DriverError> {
        let existing = db::listening_draft(&self.pool, step.owner_id, step.import_id).await?;
        if let Some((_, version, true)) = existing {
            let revision: i32 =
                sqlx::query_scalar("SELECT revision FROM section_versions WHERE id = $1")
                    .bind(version)
                    .fetch_one(&self.pool)
                    .await?;
            return Ok(Ok(Saved::Kept { revision }));
        }
        let ctx = Ctx {
            now: self.clock.now(),
            ids: self.ids.as_ref(),
        };
        let mut tx = self.pool.begin().await?;
        let known = match existing {
            Some((test, _, _)) => Some(test),
            None => db::test_of_import(&self.pool, step.owner_id, step.import_id).await?,
        };
        let test_id = match known {
            Some(test) => test,
            None => {
                let set = create_test_set(&mut tx, ctx, step.owner_id, title, SOURCE_KIND).await?;
                create_test(
                    &mut tx,
                    ctx,
                    step.owner_id,
                    &NewTest {
                        title,
                        source_kind: SOURCE_KIND,
                        test_set_id: Some(set),
                        number: Some(1),
                    },
                )
                .await?
            }
        };
        match save_section_draft(
            &mut tx,
            ctx,
            step.owner_id,
            test_id,
            Skill::Listening,
            Some(step.import_id),
            content,
        )
        .await
        {
            Ok(saved) => {
                tx.commit().await?;
                Ok(Ok(Saved::Written {
                    revision: saved.revision,
                    questions: saved.question_count,
                }))
            }
            Err(SaveError::Invalid(errors)) => {
                let fields: Vec<&str> = errors.iter().map(|e| e.field.as_str()).take(10).collect();
                tracing::warn!(import_id = %step.import_id, fields = ?fields, "the recognised section is not valid");
                Ok(Err(StepEnd::fail("NEEDS_CHECK", true)))
            }
            Err(SaveError::Database(error)) => Err(error.into()),
            Err(SaveError::NotFound | SaveError::VersionLocked) => {
                Ok(Err(StepEnd::fail("INTERNAL", true)))
            }
        }
    }

    pub(super) async fn transcribed(&self, step: &AskedStep) -> Result<StepEnd, DriverError> {
        let files = db::files(&self.pool, step.import_id).await?;
        let left_out = db::rejected_files(&self.pool, step.import_id).await?;
        let entries = audio_entries(&files, &left_out);
        let specs: Vec<Spec> = entries
            .iter()
            .filter(|(_, file)| !file.rejected)
            .map(|(part, file)| Spec {
                scope: part.to_string(),
                kind: KIND_STT,
                input: json!({
                    "import_id": step.import_id,
                    "part": part,
                    "file_id": file.id,
                    "source_key": file.storage_key,
                }),
            })
            .collect();
        let ended = match self.run_phase(step, "stt", &specs).await? {
            Phase::Waiting => return Ok(StepEnd::Wait),
            Phase::Finished(ended) => ended,
        };
        let mut parts: Vec<Value> = Vec::new();
        let mut problems: Vec<FileProblem> = Vec::new();
        let mut failed = 0;
        let mut ended = ended.iter();
        for (part, file) in &entries {
            if file.rejected {
                failed += 1;
                let code = file.problem_code.as_deref().unwrap_or("FILE_REJECTED");
                parts.push(json!({"part": part, "status": "failed", "code": code}));
                continue;
            }
            let Some(end) = ended.next() else {
                return Ok(StepEnd::fail("INTERNAL", true));
            };
            let (code, blamed) = match &end.failure {
                Some(failure) => (
                    failure.code.clone(),
                    blames_the_file(&failure.code, failure.retryable),
                ),
                None => {
                    let result = early!(self.fetch(step, end.job_id).await?);
                    match shaped(result, "stt_words@1") {
                        Ok((output, _)) => {
                            parts.push(json!({
                                "part": part,
                                "status": "done",
                                "duration_ms": output["duration_ms"],
                                "word_count": output["word_count"],
                            }));
                            continue;
                        }
                        Err(_) => ("NEEDS_CHECK".to_owned(), false),
                    }
                }
            };
            failed += 1;
            parts.push(json!({"part": part, "status": "failed", "code": code}));
            if blamed {
                problems.push(FileProblem {
                    file_id: file.id,
                    code,
                    part: Some(*part),
                    page: None,
                });
            }
        }
        Ok(StepEnd::Done {
            output_hash: hash_json(&json!({"parts": parts})),
            result: json!({"parts": parts}),
            warnings: failed,
            problems,
        })
    }

    pub(super) async fn aligned(&self, step: &AskedStep) -> Result<StepEnd, DriverError> {
        let Some((_, version, _)) =
            db::listening_draft(&self.pool, step.owner_id, step.import_id).await?
        else {
            return Ok(StepEnd::fail("INTERNAL", true));
        };
        let files = db::files(&self.pool, step.import_id).await?;
        let audio = audio_entries(&files, &[]);
        let transcribed = db::step_result(
            &self.pool,
            step.import_id,
            crate::domain::flow::Step::Transcribed,
        )
        .await?
        .unwrap_or_else(|| json!({"parts": []}));
        let mut stt: Vec<SttPart> = Vec::new();
        let mut failures: BTreeMap<i32, String> = BTreeMap::new();
        for item in transcribed["parts"].as_array().into_iter().flatten() {
            let Some(part) = item["part"].as_i64().and_then(|p| i32::try_from(p).ok()) else {
                continue;
            };
            match (
                item["status"].as_str(),
                audio.iter().find(|(p, _)| i64::from(*p) == i64::from(part)),
            ) {
                (Some("done"), Some((_, file))) => stt.push(SttPart {
                    part,
                    file_id: file.id,
                    duration_ms: item["duration_ms"]
                        .as_i64()
                        .and_then(|d| i32::try_from(d).ok()),
                }),
                _ => {
                    failures.insert(
                        part,
                        item["code"].as_str().unwrap_or("STT_FAILED").to_owned(),
                    );
                }
            }
        }
        let pages = db::pages(&self.pool, step.import_id).await?;
        let all = numbered(&pages);
        let transcript_pages = with_role(&all, "listening_transcript");
        if transcript_pages.len() > MAX_TRANSCRIPT_PAGES {
            return Ok(StepEnd::fail("TOO_MANY_PAGES", false));
        }
        let transcript = if transcript_pages.is_empty() {
            None
        } else {
            let spec = Spec {
                scope: String::new(),
                kind: KIND_TRANSCRIPT,
                input: json!({
                    "import_id": step.import_id,
                    "pages": image_refs(&transcript_pages),
                }),
            };
            let ended = match self.run_phase(step, "transcript", &[spec]).await? {
                Phase::Waiting => return Ok(StepEnd::Wait),
                Phase::Finished(ended) => ended,
            };
            if let Some(end) = failure_of(&ended) {
                return Ok(end);
            }
            let result = early!(self.fetch(step, ended[0].job_id).await?);
            Some(early!(shaped(result, "transcript@1")).0)
        };
        let mut specs: Vec<Spec> = Vec::new();
        for part in &stt {
            let sentences = sentences_of(transcript.as_ref(), part.part);
            if sentences.is_empty() {
                continue;
            }
            let input = json!({
                "import_id": step.import_id,
                "part": part.part,
                "words_key": format!(
                    "imports/{}/{}/stt/part{}.json", step.owner_id, step.import_id, part.part
                ),
                "sentences": sentences,
            });
            let size = serde_json::to_vec(&input).map_or(usize::MAX, |bytes| bytes.len());
            if size > MAX_ALIGN_INPUT_BYTES || sentences.len() > MAX_ALIGN_SENTENCES {
                failures.insert(part.part, "INPUT_TOO_LARGE".to_owned());
                continue;
            }
            specs.push(Spec {
                scope: part.part.to_string(),
                kind: KIND_ALIGN,
                input,
            });
        }
        let ended = match self.run_phase(step, "align", &specs).await? {
            Phase::Waiting => return Ok(StepEnd::Wait),
            Phase::Finished(ended) => ended,
        };
        let mut aligned = AlignedParts::new();
        for end in &ended {
            let Ok(part) = end.scope.parse::<i32>() else {
                continue;
            };
            if let Some(failure) = &end.failure {
                failures.insert(part, failure.code.clone());
                continue;
            }
            let result = early!(self.fetch(step, end.job_id).await?);
            match shaped(result, "alignment@1") {
                Ok((output, _)) => {
                    aligned.insert(part, aligned_sentences(&output));
                }
                Err(_) => {
                    failures.insert(part, "NEEDS_CHECK".to_owned());
                }
            }
        }
        let good: Vec<SttPart> = stt
            .into_iter()
            .filter(|part| !failures.contains_key(&part.part))
            .collect();
        let printed = |seq: i64| {
            usize::try_from(seq)
                .ok()
                .and_then(|seq| seq.checked_sub(1))
                .and_then(|index| pages.get(index))
                .and_then(|page| page.printed_number.as_deref())
                .and_then(|text| text.parse::<i32>().ok())
        };
        let mut merged = merge::build(transcript.as_ref(), &good, &aligned, &printed);
        if let Some((part, video_id)) = db::embed_of_import(&self.pool, step.import_id).await? {
            merged.embeds.push(Embed {
                part,
                provider: EMBED_YOUTUBE.to_owned(),
                video_id,
            });
        }
        for part in good.iter().filter(|_| self.objects.is_some()) {
            if !sentences_of(transcript.as_ref(), part.part).is_empty() {
                continue;
            }
            let key = format!(
                "imports/{}/{}/stt/part{}.json",
                step.owner_id, step.import_id, part.part
            );
            match self.heard_words(&key).await {
                Heard::Words(words) => {
                    let sentences = sentences_from_words(&words);
                    if !sentences.is_empty() {
                        merged.transcripts.push(Transcript {
                            part: part.part,
                            source: TranscriptSource::Stt,
                            revision: 1,
                            sentences,
                        });
                    }
                }
                Heard::Unavailable => return Ok(StepEnd::fail("STT_WORDS_UNAVAILABLE", true)),
                Heard::Unusable => {
                    failures.insert(part.part, "STT_FAILED".to_owned());
                }
            }
        }
        let mut tx = self.pool.begin().await?;
        let ctx = Ctx {
            now: self.clock.now(),
            ids: self.ids.as_ref(),
        };
        merge::apply(&mut tx, ctx, version, &merged).await?;
        tx.commit().await?;
        if let Err(error) = self.start_suggestion(step, version).await {
            tracing::warn!(import_id = %step.import_id, error = %error, "the answers could not be asked for");
        }
        let mut part_numbers: Vec<i32> = audio.iter().map(|(part, _)| *part).collect();
        part_numbers.extend(failures.keys().copied());
        part_numbers.sort_unstable();
        part_numbers.dedup();
        let mut parts: Vec<Value> = Vec::new();
        for part in &part_numbers {
            match failures.get(part) {
                Some(code) => parts.push(json!({"part": part, "status": "failed", "code": code})),
                None => parts.push(json!({"part": part, "status": "done"})),
            }
        }
        let bad = i32::try_from(parts.iter().filter(|p| p["status"] == "failed").count())
            .unwrap_or(i32::MAX);
        Ok(done(
            json!({
                "parts": parts,
                "sentences": merged.transcripts.iter().map(|t| t.sentences.len()).sum::<usize>(),
                "evidence": merged.evidence.len(),
            }),
            bad,
        ))
    }
}

/// The audio file of each part of the confirmed map: the lowest test number in the map. `left_out`
/// are the rejected files: they keep their place so the part shows as failed.
fn audio_entries<'a>(files: &'a [FileInfo], left_out: &'a [FileInfo]) -> Vec<(i32, &'a FileInfo)> {
    let all = || files.iter().chain(left_out);
    let lowest = all().filter_map(|file| file.audio_test).min();
    let mut entries: Vec<(i32, &FileInfo)> = all()
        .filter(|file| file.audio_test.is_some() && file.audio_test == lowest)
        .filter_map(|file| Some((file.audio_part?, file)))
        .collect();
    entries.sort_by_key(|(part, _)| *part);
    entries
}

fn sentences_of(transcript: Option<&Value>, part: i32) -> Vec<Value> {
    let Some(transcript) = transcript else {
        return Vec::new();
    };
    transcript["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["part"].as_i64() == Some(i64::from(part)))
        .flat_map(|item| item["sentences"].as_array().into_iter().flatten())
        .map(|sentence| json!({"seq": sentence["seq"], "text": sentence["text"]}))
        .collect()
}

fn aligned_sentences(output: &Value) -> BTreeMap<i32, Aligned> {
    output["sentences"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let seq = i32::try_from(item["seq"].as_i64()?).ok()?;
            Some((
                seq,
                Aligned {
                    start_ms: i32::try_from(item["start_ms"].as_i64()?).ok()?,
                    end_ms: i32::try_from(item["end_ms"].as_i64()?).ok()?,
                    match_ratio: serde_json::from_value::<f32>(item["match_ratio"].clone()).ok()?,
                    low_match: item["low_match"].as_bool().unwrap_or(false),
                },
            ))
        })
        .collect()
}
