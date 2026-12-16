//! Imports, their files and steps. Every change of state runs in one transaction that also
//! writes the events and raises the revision. A function takes the owner, or is named
//! `*_by_worker` and takes the import id from the row it reads.

use std::collections::{BTreeMap, BTreeSet};

use common::events::{EnqueueError, NewEvent, Outbox};
use common::problem::FieldError;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::Ctx;
use crate::domain::audio_names;
use crate::domain::canon::{hash_json, hex};
use crate::domain::flow::{
    Action, AudioMapItem, Facts, FileFact, FileKind, ImportKind, ORDER, Plan, Status, Step,
    StepState, WHOLE_IMPORT, initial_status, input_hash, plan, progress_percent, state_name,
};
use crate::domain::limits::MAX_FILES_PER_IMPORT;
use crate::domain::problems::{Fix, fix_of};
use crate::domain::youtube::video_id;

pub const REQUESTED_EVENT: &str = "content.import.requested.v1";
pub const PROGRESSED_EVENT: &str = "content.import.progressed.v1";
const MAX_RESULT_BYTES: usize = 16 * 1024;
const MAX_TESTS_IN_BOOK: usize = 4;
/// `paged` ends with this when every PDF and photo was rejected: the import is `rejected`.
pub const CODE_NO_USABLE_FILE: &str = "NO_USABLE_FILE";
/// A slot whose file is bad again after this many files is rejected.
const REJECT_AT_ATTEMPTS: i32 = 2;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("not found")]
    NotFound,
    #[error("none of the files can be used")]
    NoUsableFile,
    #[error("the same files were imported before")]
    Duplicate { existing: Uuid },
    #[error("this kind is not available yet")]
    NotAvailable,
    #[error("a field is invalid")]
    Validation(Vec<FieldError>),
    #[error("a part is given twice")]
    PartDuplicated(Vec<FieldError>),
    #[error("the step has not finished")]
    NotReady,
    #[error("the step did not fail")]
    StepNotFailed,
    #[error("the slot has no open problem")]
    NoProblem,
    #[error("the slot was already tried twice, or the file is the same")]
    RejectedAgain,
    #[error("the import is not a draft any more")]
    NotADraft,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("cannot write the event: {0}")]
    Event(#[from] EnqueueError),
}

/// The time, the id source and the outbox of one change.
#[derive(Clone, Copy)]
pub struct ImportEnv<'a> {
    pub ctx: Ctx<'a>,
    pub outbox: &'a Outbox,
}

#[derive(Debug, Clone)]
pub struct NewImport {
    pub kind: ImportKind,
    pub file_ids: Vec<Uuid>,
    pub youtube_url: Option<String>,
    /// The Listening part the video belongs to (1 to 4); `None` is part 1.
    pub youtube_part: Option<i32>,
}

/// How one audio part went in `transcribed` or `aligned`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartView {
    pub part: i32,
    pub done: bool,
    pub code: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StepView {
    pub step: Step,
    pub status: Status,
    pub warnings: i32,
    pub code: Option<String>,
    pub retryable: Option<bool>,
    pub parts: Option<Vec<PartView>>,
    /// Files the step left out: `(file_id, code)`.
    pub skipped: Option<Vec<(Uuid, String)>>,
}

fn skipped_of(result: &Value) -> Option<Vec<(Uuid, String)>> {
    let items = result["skipped"].as_array()?;
    Some(
        items
            .iter()
            .filter_map(|item| {
                Some((
                    Uuid::parse_str(item["file_id"].as_str()?).ok()?,
                    item["code"].as_str()?.to_owned(),
                ))
            })
            .collect(),
    )
}

/// The note a done step may carry, for example `DRAFT_KEPT`, and the parts of an audio step.
fn parts_of(result: &Value) -> Option<Vec<PartView>> {
    let items = result["parts"].as_array()?;
    Some(
        items
            .iter()
            .filter_map(|item| {
                Some(PartView {
                    part: i32::try_from(item["part"].as_i64()?).ok()?,
                    done: item["status"].as_str()? == "done",
                    code: item["code"].as_str().map(str::to_owned),
                })
            })
            .collect(),
    )
}

#[derive(sqlx::FromRow)]
struct ViewRow {
    name: String,
    status: String,
    code: Option<String>,
    retryable: Option<bool>,
    warnings: i32,
    result: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportView {
    pub id: Uuid,
    pub kind: ImportKind,
    pub state: String,
    pub selected_tests: Vec<i32>,
    pub steps: Vec<StepView>,
    /// Questions and questions that need a check, when a draft Listening section exists.
    pub listening: Option<(i64, i64)>,
    /// The files that went wrong, by slot.
    pub problems: Vec<ProblemView>,
    /// Pages kept as originals: `(skill, pages)`, in the order reading, writing, speaking.
    pub originals: Vec<(String, i64)>,
    pub revision: i32,
}

/// One bad file of an import, never with its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemView {
    pub slot: i32,
    pub file_id: Uuid,
    pub step: String,
    pub code: String,
    pub part: Option<i32>,
    pub page: Option<i32>,
    pub fix: Fix,
    pub rejected: bool,
    pub attempts: i32,
}

/// A file a step could not read, as the driver tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileProblem {
    pub file_id: Uuid,
    pub code: String,
    pub part: Option<i32>,
    pub page: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSummary {
    pub id: Uuid,
    pub kind: String,
    pub state: String,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    /// Not completed and nobody touched it for `STALE_DRAFT_DAYS`: the person is asked, nothing
    /// is deleted.
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedTest {
    pub n: i32,
    pub printed_page: i32,
    pub skills: Vec<String>,
    pub audio_matched: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapEntry {
    pub file_id: Uuid,
    pub test: i32,
    pub part: i32,
}

#[derive(Debug, Clone)]
pub enum Outcome {
    Done {
        result: Value,
        output_hash: Vec<u8>,
        warnings: i32,
    },
    Failed {
        code: String,
        retryable: bool,
    },
    Progress {
        percent: i32,
    },
}

/// What a worker says about one run of one step: which run it is and how it ended.
#[derive(Debug, Clone)]
pub struct StepReport<'a> {
    pub import_id: Uuid,
    pub step: Step,
    pub scope: &'a str,
    pub attempt: i32,
    pub input_hash: &'a [u8],
    pub outcome: Outcome,
    /// The files the step could not read: written on their slots with the result.
    pub problems: &'a [FileProblem],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    Applied,
    Ignored,
}

#[derive(sqlx::FromRow)]
struct ImportRow {
    id: Uuid,
    owner_id: Uuid,
    kind: String,
    selected_tests: Vec<i32>,
    revision: i32,
}

#[derive(sqlx::FromRow)]
struct StepRow {
    name: String,
    status: String,
    attempt: i32,
    input_hash: Option<Vec<u8>>,
    output_hash: Option<Vec<u8>>,
}

#[derive(sqlx::FromRow)]
struct FileRow {
    file_id: Uuid,
    sha256: String,
    kind: String,
    audio_test: Option<i32>,
    audio_part: Option<i32>,
    rejected_at: Option<OffsetDateTime>,
}

/// What changed in one call: the steps whose status moved, for the progress events.
#[derive(Default)]
struct Changes {
    moved: Vec<(Step, Status)>,
}

impl Changes {
    fn is_empty(&self) -> bool {
        self.moved.is_empty()
    }
}

fn kind_of(row: &ImportRow) -> Result<ImportKind, ImportError> {
    ImportKind::parse(&row.kind).ok_or(ImportError::Database(sqlx::Error::Decode(
        "unknown import kind".into(),
    )))
}

async fn lock_owned(
    tx: &mut Transaction<'_, Postgres>,
    owner_id: Uuid,
    id: Uuid,
) -> Result<ImportRow, ImportError> {
    sqlx::query_as(
        "SELECT id, owner_id, kind, selected_tests, revision FROM imports \
         WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .bind(owner_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(ImportError::NotFound)
}

/// For the worker that reports a result: the owner comes from the row.
async fn lock_by_worker(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<Option<ImportRow>, ImportError> {
    Ok(sqlx::query_as(
        "SELECT id, owner_id, kind, selected_tests, revision FROM imports \
         WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?)
}

async fn load_step_rows(
    tx: &mut Transaction<'_, Postgres>,
    import_id: Uuid,
) -> Result<Vec<StepRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT name, status, attempt, input_hash, output_hash \
         FROM import_steps WHERE import_id = $1 AND scope = ''",
    )
    .bind(import_id)
    .fetch_all(&mut **tx)
    .await
}

async fn load_file_rows(
    tx: &mut Transaction<'_, Postgres>,
    import_id: Uuid,
) -> Result<Vec<FileRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT f.id AS file_id, f.sha256, f.kind, i.audio_test, i.audio_part, i.rejected_at \
         FROM import_files i JOIN files f ON f.id = i.file_id \
         WHERE i.import_id = $1 ORDER BY i.slot",
    )
    .bind(import_id)
    .fetch_all(&mut **tx)
    .await
}

fn step_states(rows: &[StepRow]) -> BTreeMap<Step, StepState> {
    rows.iter()
        .filter_map(|row| {
            Some((
                Step::parse(&row.name)?,
                StepState {
                    status: Status::parse(&row.status)?,
                    input_hash: row.input_hash.clone(),
                    output_hash: row.output_hash.clone(),
                },
            ))
        })
        .collect()
}

async fn load_facts(
    tx: &mut Transaction<'_, Postgres>,
    import: &ImportRow,
) -> Result<Facts, ImportError> {
    let kind = kind_of(import)?;
    let files = load_file_rows(tx, import.id).await?;
    let steps = step_states(&load_step_rows(tx, import.id).await?);
    let kept = files.iter().filter(|file| file.rejected_at.is_none());
    let file_facts = kept
        .clone()
        .filter_map(|file| {
            Some(FileFact {
                kind: FileKind::parse(&file.kind)?,
                sha256: file.sha256.clone(),
            })
        })
        .collect();
    let audio_map = kept
        .filter_map(|file| {
            Some(AudioMapItem {
                file_id: file.file_id,
                test: file.audio_test?,
                part: file.audio_part?,
            })
        })
        .collect();
    Ok(Facts {
        kind,
        files: file_facts,
        selected_tests: import.selected_tests.clone(),
        audio_map,
        steps,
    })
}

pub(crate) async fn emit(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    owner_id: Uuid,
    name: &str,
    payload: Value,
) -> Result<(), EnqueueError> {
    env.outbox
        .enqueue(
            tx,
            NewEvent {
                name: name.to_owned(),
                payload,
                user_id: Some(owner_id),
                trace_id: common::trace::current(),
            },
        )
        .await?;
    Ok(())
}

fn audio_map_json(facts: &Facts) -> Vec<Value> {
    let mut map: Vec<&AudioMapItem> = facts.audio_map.iter().collect();
    map.sort_by_key(|item| (item.test, item.part, item.file_id));
    map.into_iter()
        .map(|item| json!({"file_id": item.file_id, "test": item.test, "part": item.part}))
        .collect()
}

/// Puts the import on the way: resets stale steps, asks a worker for the next step or finishes
/// a local one, until nothing is left to do. Returns what moved.
async fn advance(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    import: &ImportRow,
) -> Result<Changes, ImportError> {
    let mut changes = Changes::default();
    for _ in 0..ORDER.len() {
        let facts = load_facts(tx, import).await?;
        let Plan { resets, action } = plan(&facts);
        for step in &resets {
            sqlx::query(
                "UPDATE import_steps SET status = 'pending', input_hash = NULL, output_hash = NULL, \
                 result = NULL, code = NULL, retryable = NULL, warnings = 0, started_at = NULL, \
                 finished_at = NULL WHERE import_id = $1 AND name = $2 AND scope = ''",
            )
            .bind(import.id)
            .bind(step.as_str())
            .execute(&mut **tx)
            .await?;
            changes.moved.push((*step, Status::Pending));
        }
        match action {
            None => break,
            Some(Action::Run { step, input_hash }) => {
                let attempt: i32 = sqlx::query_scalar(
                    "UPDATE import_steps SET attempt = attempt + 1, input_hash = $3, status = 'pending' \
                     WHERE import_id = $1 AND name = $2 AND scope = '' RETURNING attempt",
                )
                .bind(import.id)
                .bind(step.as_str())
                .bind(&input_hash)
                .fetch_one(&mut **tx)
                .await?;
                let tests = &import.selected_tests;
                let file_ids: Vec<Uuid> = {
                    let rows = load_file_rows(tx, import.id).await?;
                    rows.iter()
                        .filter(|row| row.rejected_at.is_none())
                        .map(|row| row.file_id)
                        .collect()
                };
                emit(
                    tx,
                    env,
                    import.owner_id,
                    REQUESTED_EVENT,
                    json!({
                        "import_id": import.id,
                        "step": step.as_str(),
                        "scope": WHOLE_IMPORT,
                        "attempt": attempt,
                        "input_hash": hex(&input_hash),
                        "inputs": {
                            "file_ids": file_ids,
                            "tests": tests,
                            "audio_map": audio_map_json(&facts),
                        },
                    }),
                )
                .await?;
                break;
            }
            Some(Action::FinishLocally { step, input_hash }) => {
                sqlx::query(
                    "UPDATE import_steps SET status = 'done', input_hash = $3, output_hash = $3, \
                     code = NULL, retryable = NULL, finished_at = $4 \
                     WHERE import_id = $1 AND name = $2 AND scope = ''",
                )
                .bind(import.id)
                .bind(step.as_str())
                .bind(&input_hash)
                .bind(env.ctx.now)
                .execute(&mut **tx)
                .await?;
                changes.moved.push((step, Status::Done));
            }
        }
    }
    Ok(changes)
}

/// Writes the state and a new revision, and one progress event per step that moved. Does
/// nothing when `changes` is empty and `force` is not set.
async fn settle(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    import: &ImportRow,
    changes: &Changes,
    force: bool,
    worker_percent: Option<i32>,
) -> Result<(), ImportError> {
    if changes.is_empty() && !force {
        return Ok(());
    }
    let steps = step_states(&load_step_rows(tx, import.id).await?);
    let nothing_usable: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM import_steps WHERE import_id = $1 AND status = 'failed' \
         AND code = $2)",
    )
    .bind(import.id)
    .bind(CODE_NO_USABLE_FILE)
    .fetch_one(&mut **tx)
    .await?;
    let state = if nothing_usable {
        "rejected"
    } else {
        state_name(&steps)
    };
    sqlx::query(
        "UPDATE imports SET state = $2, revision = revision + 1, updated_at = $3 WHERE id = $1",
    )
    .bind(import.id)
    .bind(state)
    .bind(env.ctx.now)
    .execute(&mut **tx)
    .await?;
    let progress = worker_percent.unwrap_or_else(|| progress_percent(&steps));
    for (step, status) in &changes.moved {
        emit(
            tx,
            env,
            import.owner_id,
            PROGRESSED_EVENT,
            json!({
                "import_id": import.id,
                "step": step.as_str(),
                "status": status.as_str(),
                "progress": progress,
            }),
        )
        .await?;
    }
    Ok(())
}

fn files_digest(
    kind: ImportKind,
    hashes: &[String],
    video: Option<&str>,
    video_part: i32,
) -> Vec<u8> {
    let mut sorted = hashes.to_vec();
    sorted.sort();
    let mut parts = json!({"kind": kind.as_str(), "files": sorted, "video": video});
    if let (Some(_), Some(map)) = (video, parts.as_object_mut()) {
        map.insert("video_part".to_owned(), json!(video_part));
    }
    hash_json(&parts)
}

pub async fn create_import(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    owner_id: Uuid,
    new: &NewImport,
) -> Result<Uuid, ImportError> {
    if new.kind == ImportKind::SpeakingSet {
        return Err(ImportError::NotAvailable);
    }
    let video = match new
        .youtube_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        Some(url) => Some(video_id(url).ok_or_else(|| {
            ImportError::Validation(vec![FieldError::new("youtube_url", "INVALID")])
        })?),
        None => None,
    };
    let video_part = new.youtube_part.unwrap_or(1);
    if new.youtube_part.is_some() && (video.is_none() || !(1..=4).contains(&video_part)) {
        return Err(ImportError::Validation(vec![FieldError::new(
            "youtube_part",
            "INVALID",
        )]));
    }
    let unique: BTreeSet<Uuid> = new.file_ids.iter().copied().collect();
    if new.file_ids.is_empty()
        || new.file_ids.len() > MAX_FILES_PER_IMPORT
        || unique.len() != new.file_ids.len()
    {
        return Err(ImportError::Validation(vec![FieldError::new(
            "file_ids", "INVALID",
        )]));
    }
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, sha256, scan_state FROM files \
         WHERE id = ANY($1) AND owner_id = $2 AND deleted_at IS NULL FOR SHARE",
    )
    .bind(&new.file_ids)
    .bind(owner_id)
    .fetch_all(&mut **tx)
    .await?;
    if rows.len() != new.file_ids.len() {
        return Err(ImportError::NotFound);
    }
    if rows.iter().any(|(_, _, scan)| scan == "infected") {
        return Err(ImportError::NoUsableFile);
    }
    let hashes: Vec<String> = rows.iter().map(|(_, sha, _)| sha.clone()).collect();
    let digest = files_digest(new.kind, &hashes, video.as_deref(), video_part);
    let import_id = env.ctx.ids.next_id();
    let inserted = sqlx::query(
        "INSERT INTO imports (id, owner_id, kind, youtube_video_id, youtube_part, files_digest, \
         created_at, updated_at) VALUES ($1, $2, $3, $4, $7, $5, $6, $6) \
         ON CONFLICT (owner_id, files_digest) WHERE deleted_at IS NULL DO NOTHING",
    )
    .bind(import_id)
    .bind(owner_id)
    .bind(new.kind.as_str())
    .bind(video.as_deref())
    .bind(&digest)
    .bind(env.ctx.now)
    .bind(video_part)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() == 0 {
        let existing: Uuid = sqlx::query_scalar(
            "SELECT id FROM imports WHERE owner_id = $1 AND files_digest = $2 AND deleted_at IS NULL",
        )
        .bind(owner_id)
        .bind(&digest)
        .fetch_one(&mut **tx)
        .await?;
        return Err(ImportError::Duplicate { existing });
    }
    for (index, file_id) in new.file_ids.iter().enumerate() {
        sqlx::query("INSERT INTO import_files (import_id, file_id, slot) VALUES ($1, $2, $3)")
            .bind(import_id)
            .bind(file_id)
            .bind(i32::try_from(index).unwrap_or(i32::MAX) + 1)
            .execute(&mut **tx)
            .await?;
    }
    for step in ORDER {
        sqlx::query(
            "INSERT INTO import_steps (import_id, name, scope, status) VALUES ($1, $2, '', $3)",
        )
        .bind(import_id)
        .bind(step.as_str())
        .bind(initial_status(new.kind, step).as_str())
        .execute(&mut **tx)
        .await?;
    }
    let import = ImportRow {
        id: import_id,
        owner_id,
        kind: new.kind.as_str().to_owned(),
        selected_tests: Vec::new(),
        revision: 1,
    };
    let changes = advance(tx, env, &import).await?;
    settle(tx, env, &import, &changes, false, None).await?;
    Ok(import_id)
}

fn tests_of(result: &Value) -> Vec<DetectedTest> {
    result["tests"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(DetectedTest {
                        n: i32::try_from(item["n"].as_i64()?).ok()?,
                        printed_page: i32::try_from(item["printed_page"].as_i64()?).ok()?,
                        skills: item["skills"]
                            .as_array()?
                            .iter()
                            .filter_map(|skill| skill.as_str().map(str::to_owned))
                            .collect(),
                        audio_matched: item["audio_matched"].as_bool()?,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tests the detection step found, once it is done.
pub async fn detected_tests(
    pool: &PgPool,
    owner_id: Uuid,
    import_id: Uuid,
) -> Result<Vec<DetectedTest>, ImportError> {
    let row: Option<(String, Option<Value>)> = sqlx::query_as(
        "SELECT s.status, s.result FROM import_steps s JOIN imports i ON i.id = s.import_id \
         WHERE i.id = $1 AND i.owner_id = $2 AND i.deleted_at IS NULL \
           AND s.name = 'tests_detected' AND s.scope = ''",
    )
    .bind(import_id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await?;
    match row {
        None => Err(ImportError::NotFound),
        Some((status, Some(result))) if status == "done" => Ok(tests_of(&result)),
        Some(_) => Err(ImportError::NotReady),
    }
}

pub async fn select_tests(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    owner_id: Uuid,
    import_id: Uuid,
    tests: &[i32],
) -> Result<(), ImportError> {
    let import = lock_owned(tx, owner_id, import_id).await?;
    if kind_of(&import)? != ImportKind::Book {
        return Err(ImportError::Validation(vec![FieldError::new(
            "tests",
            "NOT_A_BOOK",
        )]));
    }
    let detected: Option<(String, Option<Value>)> = sqlx::query_as(
        "SELECT status, result FROM import_steps \
         WHERE import_id = $1 AND name = 'tests_detected' AND scope = ''",
    )
    .bind(import.id)
    .fetch_optional(&mut **tx)
    .await?;
    let found = match detected {
        Some((status, Some(result))) if status == "done" => tests_of(&result),
        _ => return Err(ImportError::NotReady),
    };
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    if tests.is_empty() || tests.len() > MAX_TESTS_IN_BOOK {
        errors.push(FieldError::new("tests", "INVALID"));
    }
    for (index, number) in tests.iter().enumerate() {
        let field = format!("tests[{index}]");
        if !found.iter().any(|test| test.n == *number) {
            errors.push(FieldError::new(&field, "NOT_DETECTED"));
        } else if !seen.insert(*number) {
            errors.push(FieldError::new(&field, "DUPLICATE"));
        }
    }
    if !errors.is_empty() {
        return Err(ImportError::Validation(errors));
    }
    let mut chosen = tests.to_vec();
    chosen.sort_unstable();
    let step_done: bool = sqlx::query_scalar(
        "SELECT status = 'done' FROM import_steps \
         WHERE import_id = $1 AND name = 'tests_selected' AND scope = ''",
    )
    .bind(import.id)
    .fetch_one(&mut **tx)
    .await?;
    if step_done && import.selected_tests == chosen {
        return Ok(());
    }
    sqlx::query("UPDATE imports SET selected_tests = $2 WHERE id = $1")
        .bind(import.id)
        .bind(&chosen)
        .execute(&mut **tx)
        .await?;
    let output = hash_json(&json!({"tests": chosen}));
    sqlx::query(
        "UPDATE import_steps SET status = 'done', output_hash = $2, input_hash = NULL, \
         code = NULL, retryable = NULL, finished_at = $3 \
         WHERE import_id = $1 AND name = 'tests_selected' AND scope = ''",
    )
    .bind(import.id)
    .bind(&output)
    .bind(env.ctx.now)
    .execute(&mut **tx)
    .await?;
    let import = ImportRow {
        selected_tests: chosen,
        ..import
    };
    let mut changes = Changes::default();
    changes.moved.push((Step::TestsSelected, Status::Done));
    let later = advance(tx, env, &import).await?;
    changes.moved.extend(later.moved);
    settle(tx, env, &import, &changes, true, None).await?;
    Ok(())
}

/// The map as confirmed, in the order of test and part.
pub async fn audio_map(
    pool: &PgPool,
    owner_id: Uuid,
    import_id: Uuid,
) -> Result<Vec<MapEntry>, ImportError> {
    let rows: Vec<(Uuid, i32, i32)> = sqlx::query_as(
        "SELECT f.file_id, f.audio_test, f.audio_part FROM import_files f \
         JOIN imports i ON i.id = f.import_id \
         WHERE i.id = $1 AND i.owner_id = $2 AND i.deleted_at IS NULL AND f.audio_test IS NOT NULL \
         ORDER BY f.audio_test, f.audio_part",
    )
    .bind(import_id)
    .bind(owner_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(file_id, test, part)| MapEntry {
            file_id,
            test,
            part,
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapOrigin {
    Confirmed,
    Suggested,
    None,
}

impl MapOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Suggested => "suggested",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapFile {
    pub file_id: Uuid,
    pub filename: String,
    pub duration_ms: Option<i32>,
    pub test: Option<i32>,
    pub part: Option<i32>,
    pub origin: MapOrigin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioMapView {
    pub confirmed: bool,
    pub items: Vec<MapFile>,
}

/// The audio files of the import with their confirmed test and part, or, while nothing is
/// confirmed, the part their names suggest. Nothing is written.
pub async fn audio_map_view(
    pool: &PgPool,
    owner_id: Uuid,
    import_id: Uuid,
) -> Result<AudioMapView, ImportError> {
    let chosen: Vec<i32> = sqlx::query_scalar(
        "SELECT selected_tests FROM imports WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL",
    )
    .bind(import_id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await?
    .ok_or(ImportError::NotFound)?;
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        original_name: String,
        duration_ms: Option<i32>,
        audio_test: Option<i32>,
        audio_part: Option<i32>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT f.id, f.original_name, f.duration_ms, i.audio_test, i.audio_part \
         FROM import_files i JOIN files f ON f.id = i.file_id \
         WHERE i.import_id = $1 AND f.kind = 'audio' ORDER BY i.slot",
    )
    .bind(import_id)
    .fetch_all(pool)
    .await?;
    let confirmed = rows.iter().any(|row| row.audio_test.is_some());
    let names: Vec<&str> = rows.iter().map(|row| row.original_name.as_str()).collect();
    let guesses = if confirmed {
        vec![None; rows.len()]
    } else {
        audio_names::suggest(&names, &chosen)
    };
    let items = rows
        .iter()
        .zip(guesses)
        .map(|(row, guess)| {
            let (test, part, origin) = match (row.audio_test.zip(row.audio_part), guess) {
                (Some((test, part)), _) => (Some(test), Some(part), MapOrigin::Confirmed),
                (None, Some((test, part))) => (Some(test), Some(part), MapOrigin::Suggested),
                (None, None) => (None, None, MapOrigin::None),
            };
            MapFile {
                file_id: row.id,
                filename: row.original_name.clone(),
                duration_ms: row.duration_ms,
                test,
                part,
                origin,
            }
        })
        .collect();
    Ok(AudioMapView { confirmed, items })
}

pub async fn set_audio_map(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    owner_id: Uuid,
    import_id: Uuid,
    items: &[MapEntry],
) -> Result<Vec<MapEntry>, ImportError> {
    let import = lock_owned(tx, owner_id, import_id).await?;
    let files = load_file_rows(tx, import.id).await?;
    let audio: BTreeSet<Uuid> = files
        .iter()
        .filter(|file| file.kind == "audio" && file.rejected_at.is_none())
        .map(|file| file.file_id)
        .collect();
    let mut errors = Vec::new();
    let mut files_seen = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        if !audio.contains(&item.file_id) {
            errors.push(FieldError::new(
                &format!("items[{index}].file_id"),
                "NOT_IN_IMPORT",
            ));
        } else if !files_seen.insert(item.file_id) {
            errors.push(FieldError::new(
                &format!("items[{index}].file_id"),
                "DUPLICATE",
            ));
        }
    }
    if !errors.is_empty() {
        return Err(ImportError::Validation(errors));
    }
    let mut parts_seen = BTreeSet::new();
    let mut twice = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if !parts_seen.insert((item.test, item.part)) {
            twice.push(FieldError::new(
                &format!("items[{index}]"),
                "PART_DUPLICATED",
            ));
        }
    }
    if !twice.is_empty() {
        return Err(ImportError::PartDuplicated(twice));
    }
    let mut wanted: Vec<MapEntry> = items.to_vec();
    wanted.sort_by_key(|item| (item.test, item.part));
    let mut current: Vec<MapEntry> = files
        .iter()
        .filter(|file| file.rejected_at.is_none())
        .filter_map(|file| {
            Some(MapEntry {
                file_id: file.file_id,
                test: file.audio_test?,
                part: file.audio_part?,
            })
        })
        .collect();
    current.sort_by_key(|item| (item.test, item.part));
    if current == wanted {
        return Ok(wanted);
    }
    sqlx::query(
        "UPDATE import_files SET audio_test = NULL, audio_part = NULL WHERE import_id = $1",
    )
    .bind(import.id)
    .execute(&mut **tx)
    .await?;
    for item in &wanted {
        sqlx::query(
            "UPDATE import_files SET audio_test = $3, audio_part = $4 \
             WHERE import_id = $1 AND file_id = $2",
        )
        .bind(import.id)
        .bind(item.file_id)
        .bind(item.test)
        .bind(item.part)
        .execute(&mut **tx)
        .await?;
    }
    let changes = advance(tx, env, &import).await?;
    settle(tx, env, &import, &changes, true, None).await?;
    Ok(wanted)
}

/// Runs a failed step again. `skill` names a per-skill scope (`skill:<skill>`), which this
/// version never creates, so a call with a skill finds no failed step.
pub async fn retry(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    owner_id: Uuid,
    import_id: Uuid,
    step: &str,
    skill: Option<&str>,
) -> Result<(), ImportError> {
    let import = lock_owned(tx, owner_id, import_id).await?;
    let name = Step::parse(step)
        .ok_or_else(|| ImportError::Validation(vec![FieldError::new("step", "UNKNOWN_STEP")]))?;
    let scope = skill.map_or_else(String::new, |skill| format!("skill:{skill}"));
    let reset = sqlx::query(
        "UPDATE import_steps SET status = 'pending', input_hash = NULL, code = NULL, \
         retryable = NULL, finished_at = NULL \
         WHERE import_id = $1 AND name = $2 AND scope = $3 AND status = 'failed'",
    )
    .bind(import.id)
    .bind(name.as_str())
    .bind(&scope)
    .execute(&mut **tx)
    .await?;
    if reset.rows_affected() == 0 {
        return Err(ImportError::StepNotFailed);
    }
    let mut changes = Changes::default();
    changes.moved.push((name, Status::Pending));
    let later = advance(tx, env, &import).await?;
    changes.moved.extend(later.moved);
    settle(tx, env, &import, &changes, true, None).await?;
    Ok(())
}

fn check_result(step: Step, result: &Value) -> Result<(), ImportError> {
    let size = serde_json::to_vec(result).map_or(usize::MAX, |bytes| bytes.len());
    if size > MAX_RESULT_BYTES {
        return Err(ImportError::Validation(vec![FieldError::new(
            "result",
            "TOO_LARGE",
        )]));
    }
    if step != Step::TestsDetected {
        return Ok(());
    }
    let valid = result["tests"].as_array().is_some_and(|tests| {
        let mut numbers = BTreeSet::new();
        tests.iter().all(|test| {
            test["n"]
                .as_i64()
                .is_some_and(|n| n >= 1 && numbers.insert(n))
                && test["printed_page"].as_i64().is_some()
                && test["audio_matched"].is_boolean()
                && test["skills"].as_array().is_some_and(|skills| {
                    skills.iter().all(|skill| {
                        matches!(
                            skill.as_str(),
                            Some("listening" | "reading" | "writing" | "speaking")
                        )
                    })
                })
        })
    });
    if valid {
        Ok(())
    } else {
        Err(ImportError::Validation(vec![FieldError::new(
            "result.tests",
            "INVALID",
        )]))
    }
}

const RESET_STEP: &str = "UPDATE import_steps SET status = 'pending', input_hash = NULL, \
     output_hash = NULL, result = NULL, code = NULL, retryable = NULL, warnings = 0, \
     started_at = NULL, finished_at = NULL WHERE import_id = $1 AND name = $2 AND scope = ''";

async fn reset_step(
    tx: &mut Transaction<'_, Postgres>,
    import_id: Uuid,
    step: Step,
) -> Result<(), sqlx::Error> {
    sqlx::query(RESET_STEP)
        .bind(import_id)
        .bind(step.as_str())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Writes what the step could not read on the slot of each file. A slot whose file is bad again
/// after [`REJECT_AT_ATTEMPTS`] files is rejected: it leaves the facts of the import. Returns
/// whether a slot was rejected now.
async fn record_problems(
    tx: &mut Transaction<'_, Postgres>,
    now: OffsetDateTime,
    import_id: Uuid,
    step: Step,
    problems: &[FileProblem],
) -> Result<bool, sqlx::Error> {
    let mut rejected_now = false;
    for problem in problems {
        let row: Option<(i32, Option<OffsetDateTime>)> = sqlx::query_as(
            "SELECT attempts, rejected_at FROM import_files \
             WHERE import_id = $1 AND file_id = $2 FOR UPDATE",
        )
        .bind(import_id)
        .bind(problem.file_id)
        .fetch_optional(&mut **tx)
        .await?;
        let Some((attempts, None)) = row else {
            continue;
        };
        let reject = attempts >= REJECT_AT_ATTEMPTS;
        let code: String = problem.code.chars().take(60).collect();
        sqlx::query(
            "UPDATE import_files SET problem_code = $3, problem_step = $4, problem_part = $5, \
             problem_page = $6, rejected_at = CASE WHEN $7 THEN $8 ELSE NULL END \
             WHERE import_id = $1 AND file_id = $2",
        )
        .bind(import_id)
        .bind(problem.file_id)
        .bind(&code)
        .bind(step.as_str())
        .bind(problem.part)
        .bind(problem.page.filter(|page| *page >= 1))
        .bind(reject)
        .bind(now)
        .execute(&mut **tx)
        .await?;
        rejected_now |= reject;
    }
    Ok(rejected_now)
}

/// What a worker reports about a step. Ignored (and nothing is written) when the import is gone,
/// the attempt is not the current one, the input hash is not the one the step runs with, or the
/// step is not waiting for a result: a late answer of an old run, or the same answer twice.
pub async fn record_step_result_by_worker(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    report: StepReport<'_>,
) -> Result<Recorded, ImportError> {
    let StepReport {
        import_id,
        step,
        scope,
        attempt,
        input_hash: reported_hash,
        outcome,
        problems,
    } = report;
    let Some(import) = lock_by_worker(tx, import_id).await? else {
        return Ok(Recorded::Ignored);
    };
    if scope != WHOLE_IMPORT {
        return Ok(Recorded::Ignored);
    }
    let rows = load_step_rows(tx, import.id).await?;
    let Some(row) = rows.iter().find(|row| row.name == step.as_str()) else {
        return Ok(Recorded::Ignored);
    };
    let waiting = matches!(row.status.as_str(), "pending" | "running");
    let facts = load_facts(tx, &import).await?;
    let current = input_hash(&facts, step);
    if !waiting
        || row.attempt != attempt
        || row.input_hash.as_deref() != Some(reported_hash)
        || current.as_deref() != Some(reported_hash)
    {
        return Ok(Recorded::Ignored);
    }
    let mut changes = Changes::default();
    let mut worker_percent = None;
    let rejected = if matches!(outcome, Outcome::Progress { .. }) {
        false
    } else {
        record_problems(tx, env.ctx.now, import.id, step, problems).await?
    };
    match outcome {
        Outcome::Done {
            result,
            output_hash,
            warnings,
        } => {
            check_result(step, &result)?;
            sqlx::query(
                "UPDATE import_steps SET status = 'done', result = $3, output_hash = $4, warnings = $5, \
                 code = NULL, retryable = NULL, finished_at = $6, started_at = COALESCE(started_at, $6) \
                 WHERE import_id = $1 AND name = $2 AND scope = ''",
            )
            .bind(import.id)
            .bind(step.as_str())
            .bind(&result)
            .bind(&output_hash)
            .bind(warnings.max(0))
            .bind(env.ctx.now)
            .execute(&mut **tx)
            .await?;
            changes.moved.push((step, Status::Done));
        }
        Outcome::Failed { .. } if rejected => {
            reset_step(tx, import.id, step).await?;
            changes.moved.push((step, Status::Pending));
        }
        Outcome::Failed { code, retryable } => {
            if code.is_empty() || code.len() > 60 {
                return Err(ImportError::Validation(vec![FieldError::new(
                    "code", "INVALID",
                )]));
            }
            sqlx::query(
                "UPDATE import_steps SET status = 'failed', code = $3, retryable = $4, finished_at = $5 \
                 WHERE import_id = $1 AND name = $2 AND scope = ''",
            )
            .bind(import.id)
            .bind(step.as_str())
            .bind(&code)
            .bind(retryable)
            .bind(env.ctx.now)
            .execute(&mut **tx)
            .await?;
            changes.moved.push((step, Status::Failed));
        }
        Outcome::Progress { percent } => {
            let percent = percent.clamp(0, 100);
            sqlx::query(
                "UPDATE import_steps SET status = 'running', started_at = COALESCE(started_at, $3) \
                 WHERE import_id = $1 AND name = $2 AND scope = ''",
            )
            .bind(import.id)
            .bind(step.as_str())
            .bind(env.ctx.now)
            .execute(&mut **tx)
            .await?;
            changes.moved.push((step, Status::Running));
            worker_percent = Some(percent);
        }
    }
    let later = advance(tx, env, &import).await?;
    changes.moved.extend(later.moved);
    settle(tx, env, &import, &changes, true, worker_percent).await?;
    Ok(Recorded::Applied)
}

/// Puts the draft in the trash. A draft already in the trash answers the same. It never deletes
/// tests or files.
pub async fn delete_import(
    pool: &PgPool,
    owner_id: Uuid,
    import_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), ImportError> {
    let updated = sqlx::query(
        "UPDATE imports SET deleted_at = $3, revision = revision + 1, updated_at = $3 \
         WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL",
    )
    .bind(import_id)
    .bind(owner_id)
    .bind(now)
    .execute(pool)
    .await?;
    if updated.rows_affected() == 1 {
        return Ok(());
    }
    let own: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM imports WHERE id = $1 AND owner_id = $2)")
            .bind(import_id)
            .bind(owner_id)
            .fetch_one(pool)
            .await?;
    if own {
        Ok(())
    } else {
        Err(ImportError::NotFound)
    }
}

/// The state of one import. Takes a connection so a write can build its answer inside its own
/// transaction.
pub async fn get_import(
    conn: &mut PgConnection,
    owner_id: Uuid,
    import_id: Uuid,
) -> Result<ImportView, ImportError> {
    let (id, kind, selected_tests, revision, state): (Uuid, String, Vec<i32>, i32, String) =
        sqlx::query_as(
            "SELECT id, kind, selected_tests, revision, state FROM imports \
             WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL",
        )
        .bind(import_id)
        .bind(owner_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(ImportError::NotFound)?;
    let import = ImportRow {
        id,
        owner_id,
        kind,
        selected_tests,
        revision,
    };
    let rows: Vec<ViewRow> = sqlx::query_as(
        "SELECT name, status, code, retryable, warnings, result \
         FROM import_steps WHERE import_id = $1 AND scope = ''",
    )
    .bind(import.id)
    .fetch_all(&mut *conn)
    .await?;
    let steps = ORDER
        .into_iter()
        .filter_map(|step| {
            let row = rows.iter().find(|row| row.name == step.as_str())?;
            let status = Status::parse(&row.status)?;
            let result = row.result.as_ref().filter(|_| status == Status::Done);
            Some(StepView {
                step,
                status,
                warnings: row.warnings,
                code: row.code.clone().or_else(|| {
                    result
                        .and_then(|value| value["note"].as_str())
                        .map(str::to_owned)
                }),
                retryable: row.retryable,
                parts: result.and_then(parts_of),
                skipped: result.and_then(skipped_of),
            })
        })
        .collect();
    let listening: Option<(i64, i64)> = sqlx::query_as(
        "SELECT count(q.id), count(q.id) FILTER (WHERE cardinality(q.flags) > 0) \
         FROM questions q \
         WHERE q.section_version_id = ( \
             SELECT v.id FROM section_versions v \
             JOIN sections s ON s.id = v.section_id \
             JOIN tests t ON t.id = s.test_id \
             WHERE v.import_id = $1 AND v.state = 'draft' AND s.skill = 'listening' \
               AND t.owner_id = $2 AND t.deleted_at IS NULL \
             ORDER BY t.number NULLS FIRST, v.created_at LIMIT 1)",
    )
    .bind(import.id)
    .bind(owner_id)
    .fetch_optional(&mut *conn)
    .await?;
    let has_draft: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM section_versions v \
         JOIN sections s ON s.id = v.section_id JOIN tests t ON t.id = s.test_id \
         WHERE v.import_id = $1 AND v.state = 'draft' AND s.skill = 'listening' \
           AND t.owner_id = $2 AND t.deleted_at IS NULL)",
    )
    .bind(import.id)
    .bind(owner_id)
    .fetch_one(&mut *conn)
    .await?;
    let problems = load_problems(&mut *conn, import.id).await?;
    let originals = load_originals(&mut *conn, import.id).await?;
    Ok(ImportView {
        id: import.id,
        kind: ImportKind::parse(&import.kind).ok_or(ImportError::NotFound)?,
        state,
        selected_tests: import.selected_tests,
        steps,
        listening: listening.filter(|_| has_draft),
        problems,
        originals,
        revision: import.revision,
    })
}

#[derive(sqlx::FromRow)]
struct ProblemRow {
    slot: i32,
    file_id: Uuid,
    problem_step: Option<String>,
    problem_code: Option<String>,
    problem_part: Option<i32>,
    problem_page: Option<i32>,
    attempts: i32,
    rejected_at: Option<OffsetDateTime>,
}

/// The bad files of an import, by slot. The import is already known to be the caller's.
async fn load_problems(
    conn: &mut PgConnection,
    import_id: Uuid,
) -> Result<Vec<ProblemView>, sqlx::Error> {
    let rows: Vec<ProblemRow> = sqlx::query_as(
        "SELECT slot, file_id, problem_step, problem_code, problem_part, problem_page, attempts, \
                rejected_at \
         FROM import_files WHERE import_id = $1 AND problem_code IS NOT NULL ORDER BY slot",
    )
    .bind(import_id)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let (step, code) = (row.problem_step?, row.problem_code?);
            Some(ProblemView {
                slot: row.slot,
                file_id: row.file_id,
                fix: fix_of(&code, &step),
                step,
                code,
                part: row.problem_part,
                page: row.problem_page,
                rejected: row.rejected_at.is_some(),
                attempts: row.attempts,
            })
        })
        .collect())
}

/// The skills whose pages are only kept, in the order the contract lists them.
pub const ORIGINAL_SKILLS: [&str; 3] = ["reading", "writing", "speaking"];

/// How many pages of each kept skill the import holds now.
async fn load_originals(
    conn: &mut PgConnection,
    import_id: Uuid,
) -> Result<Vec<(String, i64)>, sqlx::Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT p.role, count(*) FROM import_pages p \
         JOIN import_files f ON f.import_id = p.import_id AND f.file_id = p.file_id \
         WHERE p.import_id = $1 AND f.rejected_at IS NULL AND p.role = ANY($2) GROUP BY p.role",
    )
    .bind(import_id)
    .bind(&ORIGINAL_SKILLS[..])
    .fetch_all(conn)
    .await?;
    Ok(ORIGINAL_SKILLS
        .iter()
        .filter_map(|skill| {
            rows.iter()
                .find(|(role, _)| role == skill)
                .map(|(role, count)| (role.clone(), *count))
        })
        .collect())
}

/// Whether the import of the owner is still a draft. An import that is not the owner's is `NotFound`.
async fn ensure_draft(
    tx: &mut Transaction<'_, Postgres>,
    import_id: Uuid,
) -> Result<(), ImportError> {
    let completed: bool =
        sqlx::query_scalar("SELECT state = 'completed' FROM imports WHERE id = $1")
            .bind(import_id)
            .fetch_one(&mut **tx)
            .await?;
    if completed {
        Err(ImportError::NotADraft)
    } else {
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct SlotRow {
    file_id: Uuid,
    sha256: String,
    kind: String,
    problem_code: Option<String>,
    problem_step: Option<String>,
    rejected_at: Option<OffsetDateTime>,
}

fn field_error(field: &str, code: &str) -> ImportError {
    ImportError::Validation(vec![FieldError::new(field, code)])
}

/// Puts another file in the slot of a bad one (F01-R09) and runs again only the steps that read
/// it. The slot needs an open problem; the new file must be the owner's, clean, different
/// bytes and of the same family. Everything is checked and written under the lock of the import.
pub async fn replace_file(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    owner_id: Uuid,
    import_id: Uuid,
    slot: i32,
    new_file_id: Uuid,
) -> Result<(), ImportError> {
    let import = lock_owned(tx, owner_id, import_id).await?;
    let old: SlotRow = sqlx::query_as(
        "SELECT i.file_id, f.sha256, f.kind, i.problem_code, i.problem_step, i.rejected_at \
         FROM import_files i JOIN files f ON f.id = i.file_id \
         WHERE i.import_id = $1 AND i.slot = $2 FOR UPDATE OF i",
    )
    .bind(import.id)
    .bind(slot)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(ImportError::NotFound)?;
    ensure_draft(tx, import.id).await?;
    if old.rejected_at.is_some() {
        return Err(ImportError::RejectedAgain);
    }
    let (Some(problem_step), Some(_)) = (old.problem_step.as_deref(), old.problem_code.as_deref())
    else {
        return Err(ImportError::NoProblem);
    };
    let new: Option<(String, String, String)> = sqlx::query_as(
        "SELECT sha256, kind, scan_state FROM files \
         WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL FOR SHARE",
    )
    .bind(new_file_id)
    .bind(owner_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (new_sha, new_kind, scan_state) = new.ok_or(ImportError::NotFound)?;
    let same_family = match (FileKind::parse(&old.kind), FileKind::parse(&new_kind)) {
        (Some(old_kind), Some(new_kind)) => old_kind.is_audio() == new_kind.is_audio(),
        _ => false,
    };
    if !same_family {
        return Err(field_error("file_id", "WRONG_KIND"));
    }
    if new_sha == old.sha256 || scan_state == "infected" {
        return Err(ImportError::RejectedAgain);
    }
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM import_files WHERE import_id = $1 AND file_id = $2)",
    )
    .bind(import.id)
    .bind(new_file_id)
    .fetch_one(&mut **tx)
    .await?;
    if used {
        return Err(field_error("file_id", "DUPLICATE"));
    }
    let (kind, youtube_video_id, youtube_part): (String, Option<String>, i32) =
        sqlx::query_as("SELECT kind, youtube_video_id, youtube_part FROM imports WHERE id = $1")
            .bind(import.id)
            .fetch_one(&mut **tx)
            .await?;
    let mut hashes: Vec<String> = sqlx::query_scalar(
        "SELECT f.sha256 FROM import_files i JOIN files f ON f.id = i.file_id \
         WHERE i.import_id = $1 AND i.slot <> $2",
    )
    .bind(import.id)
    .bind(slot)
    .fetch_all(&mut **tx)
    .await?;
    hashes.push(new_sha);
    let digest = files_digest(
        ImportKind::parse(&kind).ok_or(ImportError::NotFound)?,
        &hashes,
        youtube_video_id.as_deref(),
        youtube_part,
    );
    let clash: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM imports WHERE owner_id = $1 AND files_digest = $2 AND id <> $3 \
         AND deleted_at IS NULL",
    )
    .bind(owner_id)
    .bind(&digest)
    .bind(import.id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(existing) = clash {
        return Err(ImportError::Duplicate { existing });
    }
    sqlx::query(
        "UPDATE import_files SET file_id = $3, attempts = attempts + 1, problem_code = NULL, \
         problem_step = NULL, problem_part = NULL, problem_page = NULL \
         WHERE import_id = $1 AND slot = $2",
    )
    .bind(import.id)
    .bind(slot)
    .bind(new_file_id)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM import_pages WHERE import_id = $1 AND file_id = $2")
        .bind(import.id)
        .bind(old.file_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE imports SET files_digest = $2 WHERE id = $1")
        .bind(import.id)
        .bind(&digest)
        .execute(&mut **tx)
        .await?;
    let mut changes = Changes::default();
    let reset = sqlx::query(
        "UPDATE import_steps SET status = 'pending', input_hash = NULL, output_hash = NULL, \
         result = NULL, code = NULL, retryable = NULL, warnings = 0, started_at = NULL, \
         finished_at = NULL WHERE import_id = $1 AND name = $2 AND scope = '' AND status = 'failed'",
    )
    .bind(import.id)
    .bind(problem_step)
    .execute(&mut **tx)
    .await?;
    if reset.rows_affected() > 0
        && let Some(step) = Step::parse(problem_step)
    {
        changes.moved.push((step, Status::Pending));
    }
    let later = advance(tx, env, &import).await?;
    changes.moved.extend(later.moved);
    settle(tx, env, &import, &changes, true, None).await?;
    Ok(())
}

/// The roles that belong to Listening: their pages are read by `import.ocr`, so no page is moved
/// into or out of them here.
const LISTENING_ROLES: [&str; 3] = [
    "listening_questions",
    "listening_answers",
    "listening_transcript",
];

/// Where a page of the import goes: one of the kept skills, or `None` to leave it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageMove {
    pub page: i32,
    pub skill: Option<&'static str>,
}

/// Moves pages kept as originals to another skill, or out. Only while the import is a draft and
/// only for pages that are not Listening pages. No step runs again.
pub async fn move_originals(
    tx: &mut Transaction<'_, Postgres>,
    env: ImportEnv<'_>,
    owner_id: Uuid,
    import_id: Uuid,
    moves: &[PageMove],
) -> Result<(), ImportError> {
    let import = lock_owned(tx, owner_id, import_id).await?;
    ensure_draft(tx, import.id).await?;
    let pages: Vec<(Uuid, i32, Option<String>)> = sqlx::query_as(
        "SELECT p.file_id, p.pdf_page, p.role FROM import_pages p \
         JOIN import_files f ON f.import_id = p.import_id AND f.file_id = p.file_id \
         WHERE p.import_id = $1 AND f.rejected_at IS NULL ORDER BY f.slot, p.pdf_page FOR UPDATE OF p",
    )
    .bind(import.id)
    .fetch_all(&mut **tx)
    .await?;
    let mut roles: Vec<Option<String>> = pages.iter().map(|(_, _, role)| role.clone()).collect();
    let mut errors = Vec::new();
    let mut targets: Vec<(usize, &'static str)> = Vec::new();
    for (index, item) in moves.iter().enumerate() {
        let field = format!("moves[{index}].page");
        let position = usize::try_from(item.page)
            .ok()
            .and_then(|page| page.checked_sub(1))
            .filter(|position| *position < pages.len());
        let Some(position) = position else {
            errors.push(FieldError::new(&field, "OUT_OF_RANGE"));
            continue;
        };
        match roles[position].as_deref() {
            None => return Err(ImportError::NotReady),
            Some(role) if LISTENING_ROLES.contains(&role) => {
                errors.push(FieldError::new(&field, "PAGE_IS_LISTENING"));
                continue;
            }
            Some(_) => {}
        }
        let role = item.skill.unwrap_or("other");
        roles[position] = Some(role.to_owned());
        targets.push((position, role));
    }
    if !errors.is_empty() {
        return Err(ImportError::Validation(errors));
    }
    for (position, role) in targets {
        let (file_id, pdf_page, _) = &pages[position];
        sqlx::query(
            "UPDATE import_pages SET role = $4 WHERE import_id = $1 AND file_id = $2 AND pdf_page = $3",
        )
        .bind(import.id)
        .bind(file_id)
        .bind(pdf_page)
        .bind(role)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query("UPDATE imports SET revision = revision + 1, updated_at = $2 WHERE id = $1")
        .bind(import.id)
        .bind(env.ctx.now)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// A page of the owner's imports, newest first. `after` is the `(created_at, id)` of the last
/// row of the previous page. One more row than `limit` is read to know whether there is a next
/// page.
pub async fn list_imports(
    pool: &PgPool,
    owner_id: Uuid,
    now: OffsetDateTime,
    limit: i64,
    after: Option<(OffsetDateTime, Uuid)>,
) -> Result<Vec<ImportSummary>, sqlx::Error> {
    let rows: Vec<(Uuid, String, String, OffsetDateTime, OffsetDateTime, bool)> = sqlx::query_as(
        "SELECT id, kind, state, created_at, updated_at, \
                    (state <> 'completed' AND updated_at < $5) AS stale \
             FROM imports \
             WHERE owner_id = $1 AND deleted_at IS NULL \
               AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3)) \
             ORDER BY created_at DESC, id DESC LIMIT $4",
    )
    .bind(owner_id)
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(limit + 1)
    .bind(now - time::Duration::days(crate::domain::library::STALE_DRAFT_DAYS))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, kind, state, created_at, updated_at, stale)| ImportSummary {
                id,
                kind,
                state,
                created_at,
                updated_at,
                stale,
            },
        )
        .collect())
}

/// The storage key of a page image of an import of the owner.
pub async fn page_key(
    pool: &PgPool,
    owner_id: Uuid,
    page_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT p.storage_key FROM import_pages p JOIN imports i ON i.id = p.import_id \
         WHERE p.id = $1 AND i.owner_id = $2 AND i.deleted_at IS NULL",
    )
    .bind(page_id)
    .bind(owner_id)
    .fetch_optional(pool)
    .await
}
