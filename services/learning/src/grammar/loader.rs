//! Reads a grammar content folder, checks it as a whole, and stores it: the library of the
//! `learning-grammar` command. A folder is stored only when every file is clean, in one
//! transaction. A stored lesson version is never changed by a load.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use common::events::IdGenerator;
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;

use super::lesson_file::{
    LessonFile, MAX_FILE_BYTES, MAX_LESSON_FILES, MapTopic, Problem, check_error_codes,
    check_lesson, check_record, check_topic_map, topic_level,
};
use super::{ExerciseState, LessonState};
use crate::store::StoreError;
use crate::store::grammar::{
    self, GrammarError, Inserted, NewExercise, NewLesson, NewTopic, Release,
};

pub const USAGE: &str = "usage: learning-grammar check <folder>\n       \
learning-grammar load <folder>\n       \
learning-grammar publish --batch <name> <topic code>...\n       \
learning-grammar status";
const MAX_PRINTED_PROBLEMS: usize = 200;
const MAX_BATCH_CHARS: usize = 60;
/// Two loads or publishes at once wait for each other on this key.
const LOCK_KEY: i64 = 0x4752_414d_4c4f_4144;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Check { folder: String },
    Load { folder: String },
    Publish { batch: String, codes: Vec<String> },
    Status,
}

pub fn parse_args(args: &[String]) -> Option<Command> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["check", folder] => Some(Command::Check {
            folder: (*folder).to_owned(),
        }),
        ["load", folder] => Some(Command::Load {
            folder: (*folder).to_owned(),
        }),
        ["publish", "--batch", batch, codes @ ..] if !codes.is_empty() => Some(Command::Publish {
            batch: (*batch).to_owned(),
            codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        }),
        ["status"] => Some(Command::Status),
        _ => None,
    }
}

/// A folder that passed every check.
#[derive(Debug)]
pub struct Folder {
    pub topics: Vec<MapTopic>,
    pub lessons: Vec<LessonFile>,
    pub records: BTreeMap<(String, i32), Value>,
}

fn read_limited(root: &Path, relative: &str) -> Result<String, Problem> {
    let path = root.join(relative);
    let size = fs::metadata(&path)
        .map_err(|_| Problem::whole_file(relative, "the file cannot be read"))?
        .len();
    if size > MAX_FILE_BYTES {
        return Err(Problem::whole_file(relative, "is larger than 1 MiB"));
    }
    fs::read_to_string(&path)
        .map_err(|_| Problem::whole_file(relative, "the file cannot be read as UTF-8 text"))
}

fn json_names(root: &Path, folder: &str) -> Result<Vec<String>, Problem> {
    let path = root.join(folder);
    if !path.is_dir() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(&path)
        .map_err(|_| Problem::whole_file(folder, "the folder cannot be read"))?;
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    if names.len() > MAX_LESSON_FILES {
        return Err(Problem::whole_file(
            folder,
            format!("more than {MAX_LESSON_FILES} files"),
        ));
    }
    Ok(names)
}

fn sorted(mut problems: Vec<Problem>) -> Vec<Problem> {
    problems.sort_by(|a, b| {
        (&a.file, a.line, a.column, &a.place).cmp(&(&b.file, b.line, b.column, &b.place))
    });
    problems
}

/// Every problem of the folder, or the folder ready to store. No database, no clock.
pub fn check_folder(root: &Path) -> Result<Folder, Vec<Problem>> {
    let mut problems = Vec::new();
    let mut codes = BTreeSet::new();
    match read_limited(root, "error-codes.json") {
        Ok(text) => {
            let (found, list) = check_error_codes("error-codes.json", &text);
            problems.extend(found);
            codes = list;
        }
        Err(problem) => problems.push(problem),
    }
    let mut topics = Vec::new();
    match read_limited(root, "topic-map.json") {
        Ok(text) => {
            let outcome = check_topic_map("topic-map.json", &text, &codes);
            if outcome.refused {
                return Err(outcome.problems);
            }
            problems.extend(outcome.problems);
            topics = outcome.topics;
        }
        Err(problem) => problems.push(problem),
    }
    let lesson_names = json_names(root, "topics").map_err(|problem| vec![problem])?;
    let record_names = json_names(root, "reviews").map_err(|problem| vec![problem])?;

    let mut lessons = Vec::new();
    let mut seen: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new();
    let mut versions: BTreeSet<(String, i32)> = BTreeSet::new();
    for name in &lesson_names {
        let relative = format!("topics/{name}");
        let text = match read_limited(root, &relative) {
            Ok(text) => text,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        let stem = name.trim_end_matches(".json");
        let outcome = check_lesson(&relative, &text, stem, &codes, &topics);
        if let (Some(code), Some(version)) = (&outcome.code, outcome.version) {
            versions.insert((code.clone(), version));
        }
        if let Some(code) = &outcome.code {
            seen.entry(code.clone())
                .or_default()
                .push((relative.clone(), outcome.lines.line("code")));
        }
        problems.extend(outcome.problems);
        lessons.extend(outcome.lesson);
    }
    for (code, files) in &seen {
        if files.len() > 1 {
            for (file, line) in files {
                let others: Vec<&str> = files
                    .iter()
                    .filter(|(other, _)| other != file)
                    .map(|(other, _)| other.as_str())
                    .collect();
                problems.push(Problem {
                    file: file.clone(),
                    line: *line,
                    column: None,
                    place: "code".to_owned(),
                    message: format!("{code} is also the code of {}", others.join(", ")),
                });
            }
        }
    }

    let mut records = BTreeMap::new();
    for name in &record_names {
        let relative = format!("reviews/{name}");
        let Some(key) = record_key(name.trim_end_matches(".json")) else {
            problems.push(Problem::whole_file(
                &relative,
                "the name must look like GR-1-01-v1.json",
            ));
            continue;
        };
        let text = match read_limited(root, &relative) {
            Ok(text) => text,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        let (found, record) = check_record(&relative, &text);
        problems.extend(found);
        if !versions.contains(&key) {
            problems.push(Problem::whole_file(
                &relative,
                format!("there is no lesson file for {} version {}", key.0, key.1),
            ));
        }
        if let Some(record) = record {
            records.insert(key, record);
        }
    }

    if problems.is_empty() {
        Ok(Folder {
            topics,
            lessons,
            records,
        })
    } else {
        Err(sorted(problems))
    }
}

fn record_key(stem: &str) -> Option<(String, i32)> {
    let (code, version) = stem.rsplit_once("-v")?;
    topic_level(code)?;
    let version: i32 = version.parse().ok().filter(|version| *version >= 1)?;
    Some((code.to_owned(), version))
}

/// The lines to print for a list of problems: at most 200, then how many were left out.
pub fn render_problems(problems: &[Problem]) -> Vec<String> {
    let mut lines: Vec<String> = problems
        .iter()
        .take(MAX_PRINTED_PROBLEMS)
        .map(ToString::to_string)
        .collect();
    if problems.len() > MAX_PRINTED_PROBLEMS {
        lines.push(format!(
            "... and {} more",
            problems.len() - MAX_PRINTED_PROBLEMS
        ));
    }
    lines
}

/// What a store call can say: never a connection string, never a row.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("the database failed")]
    Database,
    #[error("the database refused topic {0}")]
    Refused(String),
    #[error(
        "{topic} version {version}{} is already stored with other content: raise `version` in the file",
        exercise.as_ref().map(|id| format!(" (exercise {id})")).unwrap_or_default()
    )]
    Changed {
        topic: String,
        version: i32,
        exercise: Option<String>,
    },
    #[error("the batch name must be 1 to 60 characters without control characters")]
    BadBatch,
    #[error("{0} is not a topic code")]
    BadCode(String),
    #[error("no checked version for: {}", .0.join(", "))]
    NotChecked(Vec<String>),
}

impl From<sqlx::Error> for LoadError {
    fn from(_: sqlx::Error) -> Self {
        Self::Database
    }
}

impl From<StoreError> for LoadError {
    fn from(_: StoreError) -> Self {
        Self::Database
    }
}

fn refused(topic: &str) -> impl Fn(GrammarError) -> LoadError + '_ {
    move |error| match error {
        GrammarError::Store(_) => LoadError::Database,
        _ => LoadError::Refused(topic.to_owned()),
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct LoadSummary {
    pub topics: usize,
    pub lessons_new: usize,
    pub lessons_unchanged: usize,
    pub lessons_checked: usize,
    pub exercises_new: usize,
    pub exercises_unchanged: usize,
}

impl LoadSummary {
    pub fn lines(&self) -> [String; 3] {
        [
            format!("topics {}", self.topics),
            format!(
                "lessons new {} unchanged {} checked {}",
                self.lessons_new, self.lessons_unchanged, self.lessons_checked
            ),
            format!(
                "exercises new {} unchanged {}",
                self.exercises_new, self.exercises_unchanged
            ),
        ]
    }
}

async fn lock(tx: &mut sqlx::PgConnection) -> Result<(), LoadError> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK_KEY)
        .execute(tx)
        .await?;
    Ok(())
}

/// Stores the map, the lesson versions that are new and their exercises, in one transaction.
pub async fn load(
    pool: &PgPool,
    folder: &Folder,
    now: OffsetDateTime,
    ids: &dyn IdGenerator,
) -> Result<LoadSummary, LoadError> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let codes: Vec<String> = folder
        .topics
        .iter()
        .map(|topic| topic.code.clone())
        .collect();
    grammar::park_positions(&mut tx, &codes).await?;
    for (index, topic) in folder.topics.iter().enumerate() {
        let position = i32::try_from(index + 1).map_err(|_| LoadError::Database)?;
        grammar::upsert_topic(
            &mut tx,
            &NewTopic {
                code: &topic.code,
                level: topic.level,
                position,
                title_vi: &topic.title_vi,
                title_en: &topic.title_en,
                error_codes: &topic.error_codes,
                prerequisites: &topic.prerequisites,
            },
            now,
        )
        .await
        .map_err(refused(&topic.code))?;
    }
    let mut summary = LoadSummary {
        topics: folder.topics.len(),
        ..LoadSummary::default()
    };
    for lesson in &folder.lessons {
        store_lesson(&mut tx, folder, lesson, now, ids, &mut summary).await?;
    }
    tx.commit().await?;
    Ok(summary)
}

async fn store_lesson(
    conn: &mut sqlx::PgConnection,
    folder: &Folder,
    lesson: &LessonFile,
    now: OffsetDateTime,
    ids: &dyn IdGenerator,
    summary: &mut LoadSummary,
) -> Result<(), LoadError> {
    let code = lesson.code.as_str();
    let record = folder.records.get(&(lesson.code.clone(), lesson.version));
    let stored = grammar::lesson_version(conn, code, lesson.version).await?;
    let state = match stored {
        Some(stored) => {
            ensure_same(conn, &stored, lesson).await?;
            summary.lessons_unchanged += 1;
            summary.exercises_unchanged += lesson.exercises.len();
            stored.state
        }
        None => {
            let created = grammar::insert_lesson(
                conn,
                &NewLesson {
                    topic_code: code,
                    version: lesson.version,
                    origin: lesson.origin,
                    content: &lesson.content,
                },
                now,
            )
            .await
            .map_err(refused(code))?;
            if created != Inserted::Created {
                return Err(LoadError::Refused(code.to_owned()));
            }
            for exercise in &lesson.exercises {
                let stored = grammar::insert_exercise(
                    conn,
                    &NewExercise {
                        exercise_id: ids.next_id(),
                        topic_code: code,
                        lesson_version: Some(lesson.version),
                        source_ref: Some(&exercise.id),
                        kind: exercise.kind,
                        origin: lesson.origin,
                        state: ExerciseState::Active,
                        error_code: &exercise.error_code,
                        content: &exercise.content,
                        content_hash: &exercise.hash,
                    },
                    now,
                )
                .await
                .map_err(refused(code))?;
                if stored != grammar::ExerciseInserted::Stored {
                    return Err(LoadError::Refused(code.to_owned()));
                }
            }
            summary.lessons_new += 1;
            summary.exercises_new += lesson.exercises.len();
            LessonState::Draft
        }
    };
    if let (LessonState::Draft, Some(record)) = (state, record) {
        grammar::move_lesson(
            conn,
            code,
            lesson.version,
            LessonState::Checked,
            now,
            Release {
                batch: None,
                reviewer: lesson.reviewer.as_deref(),
                review_record: Some(record),
            },
        )
        .await
        .map_err(refused(code))?;
        summary.lessons_checked += 1;
    }
    Ok(())
}

/// A stored version is frozen: the file must say the same thing, field by field.
async fn ensure_same(
    conn: &mut sqlx::PgConnection,
    stored: &grammar::Lesson,
    lesson: &LessonFile,
) -> Result<(), LoadError> {
    let changed = |exercise: Option<String>| LoadError::Changed {
        topic: lesson.code.clone(),
        version: lesson.version,
        exercise,
    };
    let rows: BTreeMap<String, grammar::VersionExercise> =
        grammar::version_exercises(conn, &lesson.code, lesson.version)
            .await?
            .into_iter()
            .map(|row| (row.source_ref.clone(), row))
            .collect();
    for exercise in &lesson.exercises {
        let same = rows.get(&exercise.id).is_some_and(|row| {
            row.content_hash == exercise.hash
                && row.kind == exercise.kind.as_str()
                && row.origin == lesson.origin
                && row.error_code == exercise.error_code
                && row.content == exercise.content
        });
        if !same {
            return Err(changed(Some(exercise.id.clone())));
        }
    }
    if rows.len() != lesson.exercises.len() {
        let known: BTreeSet<&str> = lesson.exercises.iter().map(|e| e.id.as_str()).collect();
        let extra = rows.keys().find(|id| !known.contains(id.as_str()));
        return Err(changed(extra.cloned()));
    }
    if stored.content != lesson.content || stored.origin != lesson.origin {
        return Err(changed(None));
    }
    Ok(())
}

/// Opens the named topics to learners: for each, the highest `checked` version is published.
/// Nothing changes unless every topic has one.
pub async fn publish(
    pool: &PgPool,
    batch: &str,
    codes: &[String],
    now: OffsetDateTime,
) -> Result<usize, LoadError> {
    let trimmed = batch.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_BATCH_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err(LoadError::BadBatch);
    }
    let mut unique: Vec<&str> = Vec::new();
    for code in codes {
        if topic_level(code).is_none() {
            return Err(LoadError::BadCode(code.clone()));
        }
        if !unique.contains(&code.as_str()) {
            unique.push(code);
        }
    }
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let mut targets = Vec::new();
    let mut missing = Vec::new();
    for code in &unique {
        match grammar::latest_checked_version(&mut tx, code).await? {
            Some(version) => targets.push((*code, version)),
            None => missing.push((*code).to_owned()),
        }
    }
    if !missing.is_empty() {
        return Err(LoadError::NotChecked(missing));
    }
    for (code, version) in &targets {
        grammar::move_lesson(
            &mut tx,
            code,
            *version,
            LessonState::Published,
            now,
            Release {
                batch: Some(trimmed),
                ..Release::default()
            },
        )
        .await
        .map_err(refused(code))?;
    }
    tx.commit().await?;
    Ok(targets.len())
}

/// One line per stored lesson version: codes and counts only.
pub async fn status(pool: &PgPool) -> Result<Vec<String>, LoadError> {
    let mut conn = pool.acquire().await?;
    let overview = grammar::lesson_overview(&mut conn).await?;
    Ok(overview
        .iter()
        .map(|line| {
            let batch = line
                .batch
                .as_ref()
                .map(|batch| format!(" batch={batch}"))
                .unwrap_or_default();
            format!(
                "{} v{} {} exercises={}{batch}",
                line.topic_code,
                line.version,
                line.state.as_str(),
                line.exercise_count
            )
        })
        .collect())
}

/// `ok: N topics in the map, M lesson files`.
pub fn ok_line(folder: &Folder) -> String {
    format!(
        "ok: {} topics in the map, {} lesson files",
        folder.topics.len(),
        folder.lessons.len()
    )
}
