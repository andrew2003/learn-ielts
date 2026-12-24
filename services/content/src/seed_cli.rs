//! The `content-seed` command: puts the AI-written Listening test of the repository into the
//! library of one user, for local end-to-end tests. It has no network surface of its own, works
//! only on a database and a file store on this machine, and prints no URL, password or key.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::db::{Service, connect};
use common::events::{Outbox, SystemClock, UuidV7Generator};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::{
    Config, DATABASE_URL_VAR, S3_ENDPOINT_VAR, host_of, is_loopback_url, resolve_s3,
};
use crate::domain::filetype::{Format, Kind};
use crate::domain::review::Visibility;
use crate::domain::tree::{
    AudioFile, Evidence, SectionContent, Sentence, Skill, Transcript, TranscriptSource,
};
use crate::driver::draft::listening_content;
use crate::store::Ctx;
use crate::store::complete::complete;
use crate::store::files::{NewFile, insert};
use crate::store::imports::ImportEnv;
use crate::store::objects::{ObjectStore, S3Store};
use crate::store::tree::{NewTest, create_test, save_section_draft};

pub const EXIT_DONE: u8 = 0;
pub const EXIT_FAILED: u8 = 1;
pub const EXIT_REFUSED: u8 = 2;

pub const DEFAULT_TITLE: &str = "AI-written test 1";
const SOURCE_KIND: &str = "user_upload";
const VISIBILITY: Visibility = Visibility::Private;
const WAV_HEADER_BYTES: usize = 44;
const USAGE: &str =
    "usage: content-seed --user-id <uuid> --fixture-dir <dir> --audio-dir <dir> [--title <text>]";

enum Stop {
    Usage(String),
    Refused(String),
    Failed(String),
}

fn failed(text: impl Into<String>) -> Stop {
    Stop::Failed(text.into())
}

struct Args {
    user_id: Uuid,
    fixture_dir: PathBuf,
    audio_dir: PathBuf,
    title: String,
}

fn parse_args(args: &[String]) -> Result<Args, Stop> {
    let mut user_id = None;
    let mut fixture_dir = None;
    let mut audio_dir = None;
    let mut title = None;
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        let slot = match flag.as_str() {
            "--user-id" => &mut user_id,
            "--fixture-dir" => &mut fixture_dir,
            "--audio-dir" => &mut audio_dir,
            "--title" => &mut title,
            _ => return Err(Stop::Usage(format!("unknown argument\n{USAGE}"))),
        };
        let value = iter
            .next()
            .ok_or_else(|| Stop::Usage(format!("{flag} needs a value\n{USAGE}")))?;
        if slot.replace(value.clone()).is_some() {
            return Err(Stop::Usage(format!("{flag} is given twice\n{USAGE}")));
        }
    }
    let missing = |name: &str| Stop::Usage(format!("{name} is required\n{USAGE}"));
    let user_id = user_id.ok_or_else(|| missing("--user-id"))?;
    let user_id = Uuid::parse_str(&user_id)
        .map_err(|_| Stop::Usage(format!("--user-id is not a UUID\n{USAGE}")))?;
    Ok(Args {
        user_id,
        fixture_dir: PathBuf::from(fixture_dir.ok_or_else(|| missing("--fixture-dir"))?),
        audio_dir: PathBuf::from(audio_dir.ok_or_else(|| missing("--audio-dir"))?),
        title: title
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_TITLE.to_owned()),
    })
}

/// Reads the settings and refuses anything that is not on this machine.
fn local_config(env: &dyn Fn(&str) -> Option<String>) -> Result<Config, Stop> {
    let config = Config::from_lookup(env).map_err(|error| Stop::Usage(error.to_string()))?;
    let database_local = host_of(&config.database_url).is_some_and(|host| {
        host == "localhost"
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    });
    if !database_local {
        return Err(Stop::Refused(format!(
            "{DATABASE_URL_VAR} is not on this machine: nothing was written"
        )));
    }
    if !is_loopback_url(&config.s3.endpoint) {
        return Err(Stop::Refused(format!(
            "{S3_ENDPOINT_VAR} is not on this machine: nothing was written"
        )));
    }
    Ok(config)
}

fn read_json(dir: &Path, name: &str) -> Result<Value, Stop> {
    let bytes = std::fs::read(dir.join(name))
        .map_err(|_| failed(format!("the fixture file {name} cannot be read")))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| failed(format!("the fixture file {name} is not JSON")))
}

struct Wav {
    part: i32,
    name: String,
    bytes: Vec<u8>,
    duration_ms: i32,
}

/// Length from the 44-byte header of a PCM WAV file.
fn wav_duration_ms(bytes: &[u8]) -> Option<i32> {
    if bytes.len() < WAV_HEADER_BYTES || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let word = |at: usize| {
        u64::from(u32::from_le_bytes([
            bytes[at],
            bytes[at + 1],
            bytes[at + 2],
            bytes[at + 3],
        ]))
    };
    let (byte_rate, data) = (word(28), word(40));
    if byte_rate == 0 {
        return None;
    }
    i32::try_from(data * 1000 / byte_rate).ok()
}

fn read_audio(fixture: &Value, audio_dir: &Path) -> Result<Vec<Wav>, Stop> {
    let mut found = Vec::new();
    for part in fixture["parts"].as_array().into_iter().flatten() {
        let number = part["number"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| failed("test.json has a part without a number"))?;
        let name = part["audio_file"]
            .as_str()
            .filter(|name| !name.contains(['/', '\\']))
            .ok_or_else(|| failed("test.json has a part without an audio file name"))?;
        let bytes = std::fs::read(audio_dir.join(name))
            .map_err(|_| failed(format!("the audio file {name} is missing")))?;
        let duration_ms = wav_duration_ms(&bytes)
            .ok_or_else(|| failed(format!("the audio file {name} is not a WAV file")))?;
        found.push(Wav {
            part: number,
            name: name.to_owned(),
            bytes,
            duration_ms,
        });
    }
    if found.len() != 4 {
        return Err(failed("test.json must name four audio parts"));
    }
    Ok(found)
}

/// The time of boundary `index` when `duration_ms` is cut into `count` even slices.
fn slice_ms(duration_ms: i32, index: usize, count: usize) -> i32 {
    let at = i128::from(duration_ms) * index as i128 / count.max(1) as i128;
    i32::try_from(at).unwrap_or(duration_ms)
}

/// The transcript of each part. The sample audio is synthetic, so the sentences share the
/// length of their file evenly.
fn transcripts(fixture: &Value, audio: &[Wav]) -> Result<Vec<(Transcript, Vec<String>)>, Stop> {
    let mut found = Vec::new();
    for wav in audio {
        let rows = fixture["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|part| part["number"] == wav.part)
            .and_then(|part| part["sentences"].as_array())
            .ok_or_else(|| failed(format!("transcripts.json has no part {}", wav.part)))?;
        let mut ids = Vec::new();
        let mut sentences = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let (Some(id), Some(text)) = (row["id"].as_str(), row["text"].as_str()) else {
                return Err(failed("transcripts.json has a sentence without id or text"));
            };
            ids.push(id.to_owned());
            sentences.push(Sentence {
                text: text.to_owned(),
                speaker: row["speaker"].as_str().map(str::to_owned),
                start_ms: Some(slice_ms(wav.duration_ms, index, rows.len())),
                end_ms: Some(slice_ms(wav.duration_ms, index + 1, rows.len())),
                underlined: false,
                words: Vec::new(),
            });
        }
        let transcript = Transcript {
            part: wav.part,
            source: TranscriptSource::Book,
            revision: 1,
            sentences,
        };
        found.push((transcript, ids));
    }
    Ok(found)
}

/// The evidence of one question, from the sentences of its own part that the key names.
fn evidence_of(
    wanted: &[String],
    transcript: &Transcript,
    ids: &[String],
) -> Result<Option<Evidence>, Stop> {
    let mut positions = Vec::new();
    for id in wanted {
        let at = ids.iter().position(|known| known == id).ok_or_else(|| {
            failed(format!(
                "answers.json names the sentence {id}, which is not in part {}",
                transcript.part
            ))
        })?;
        positions.push(at);
    }
    let named: Vec<&Sentence> = positions
        .iter()
        .filter_map(|at| transcript.sentences.get(*at))
        .collect();
    let (Some(first), Some(last)) = (named.first(), named.last()) else {
        return Ok(None);
    };
    Ok(Some(Evidence {
        text: named
            .iter()
            .map(|sentence| sentence.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        start_ms: first.start_ms,
        end_ms: last.end_ms,
        align_score: None,
        page_number: None,
        bbox: None,
        sentence_seqs: positions
            .iter()
            .filter_map(|at| i32::try_from(at + 1).ok())
            .collect(),
    }))
}

/// The recognised section with its transcripts and the evidence of every question.
fn section_content(
    test: &Value,
    answers: &Value,
    spoken: &Value,
    audio: &[Wav],
) -> Result<SectionContent, Stop> {
    let output = section_output(test, answers);
    let mut content = listening_content(&output, &[], &mut Uuid::now_v7);
    let parts = transcripts(spoken, audio)?;
    for question in content.groups.iter_mut().flat_map(|g| &mut g.questions) {
        let row = answers["answers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["number"] == question.number);
        let wanted = row.map_or_else(Vec::new, |row| texts(&row["evidence_sentence_ids"]));
        if let Some((transcript, ids)) = parts.iter().find(|(t, _)| t.part == question.part) {
            question.evidence = evidence_of(&wanted, transcript, ids)?;
        }
    }
    content.transcripts = parts
        .into_iter()
        .map(|(transcript, _)| transcript)
        .collect();
    Ok(content)
}

fn texts(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// The fixture as the content driver reads a recognised Listening section: groups with their
/// questions and printed answers, and the "either order" groups with their accepted sets.
fn section_output(test: &Value, answers: &Value) -> Value {
    let answer_rows = answers["answers"].as_array().cloned().unwrap_or_default();
    let by_number = |number: &Value| answer_rows.iter().find(|row| row["number"] == *number);
    let items = test["items"].as_array().cloned().unwrap_or_default();
    let mut groups = Vec::new();
    for (index, group) in test["groups"].as_array().into_iter().flatten().enumerate() {
        let (first, last) = (
            group["first_question"].as_i64().unwrap_or(0),
            group["last_question"].as_i64().unwrap_or(0),
        );
        let limit = match &group["word_limit"] {
            Value::Null => Value::Null,
            limit => json!({
                "words": limit["max_words"],
                "numbers": i64::from(limit["allow_number"].as_bool() == Some(true)),
            }),
        };
        let questions: Vec<Value> = items
            .iter()
            .filter(|item| (first..=last).contains(&item["number"].as_i64().unwrap_or(0)))
            .map(|item| {
                let answer = by_number(&item["number"]).map_or(
                    Value::Null,
                    |row| json!({"raw": row["raw"], "variants": row["variants"], "approve": false}),
                );
                json!({
                    "number": item["number"],
                    "part": group["part"],
                    "prompt": item["prompt"],
                    "options": item.get("options").cloned().unwrap_or(Value::Null),
                    "word_limit": limit,
                    "answer": answer,
                })
            })
            .collect();
        groups.push(json!({
            "position": index + 1,
            "part": group["part"],
            "type": group["type"],
            "first_question": first,
            "last_question": last,
            "instruction": group["instruction"],
            "shared_text": group.get("shared_text").cloned().unwrap_or(Value::Null),
            "options": group["options"],
            "questions": questions,
        }));
    }
    let mut either: Vec<(String, Vec<i64>, Vec<String>)> = Vec::new();
    for row in &answer_rows {
        let (Some(id), Some(number)) = (row["either_order_group"].as_str(), row["number"].as_i64())
        else {
            continue;
        };
        let at = match either.iter().position(|(known, _, _)| known == id) {
            Some(at) => at,
            None => {
                either.push((id.to_owned(), Vec::new(), Vec::new()));
                either.len() - 1
            }
        };
        either[at].1.push(number);
        for variant in texts(&row["variants"]) {
            if !either[at].2.contains(&variant) {
                either[at].2.push(variant);
            }
        }
    }
    let answer_groups: Vec<Value> = either
        .into_iter()
        .map(|(_, questions, accepted)| {
            json!({"questions": questions, "accepted_set": accepted, "order": "any"})
        })
        .collect();
    let mut output = Map::new();
    output.insert("groups".to_owned(), Value::Array(groups));
    output.insert("answer_groups".to_owned(), Value::Array(answer_groups));
    Value::Object(output)
}

fn sha_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

struct Uploaded {
    file_id: Uuid,
    key: String,
}

/// Puts the audio in the file store. Objects already written are named when a later one fails.
async fn upload_audio(
    objects: &dyn ObjectStore,
    user: Uuid,
    audio: &[Wav],
) -> Result<Vec<Uploaded>, Stop> {
    let mut done: Vec<Uploaded> = Vec::new();
    for wav in audio {
        let file_id = Uuid::now_v7();
        let key = format!("uploads/{user}/{file_id}");
        if let Err(error) = objects.put_object(&key, wav.bytes.clone()).await {
            let left: Vec<&str> = done.iter().map(|item| item.key.as_str()).collect();
            return Err(failed(format!(
                "the file store refused {} ({error}); objects already written: {}",
                wav.name,
                left.join(", ")
            )));
        }
        done.push(Uploaded { file_id, key });
    }
    Ok(done)
}

async fn write_test(
    pool: &PgPool,
    user: Uuid,
    title: &str,
    mut content: SectionContent,
    audio: &[Wav],
    uploaded: &[Uploaded],
) -> Result<Uuid, Stop> {
    let clock = Arc::new(SystemClock);
    let ids = Arc::new(UuidV7Generator);
    let now = common::events::Clock::now(clock.as_ref());
    let ctx = Ctx {
        now,
        ids: ids.as_ref(),
    };
    let outbox = Outbox::with_sources(Service::Content, clock.clone(), ids.clone());
    let env = ImportEnv {
        ctx,
        outbox: &outbox,
    };
    let database = |_: sqlx::Error| failed("the database refused the write");

    for (wav, file) in audio.iter().zip(uploaded) {
        content.audio.push(AudioFile {
            part: wav.part,
            position: 1,
            file_id: file.file_id,
            duration_ms: Some(wav.duration_ms),
        });
    }

    let import_id = Uuid::now_v7();
    let digest = Sha256::digest(import_id.as_bytes()).to_vec();
    let mut tx = pool.begin().await.map_err(database)?;
    for (wav, file) in audio.iter().zip(uploaded) {
        insert(
            &mut tx,
            &NewFile {
                id: file.file_id,
                owner_id: user,
                kind: Kind::Audio,
                format: Format::Wav,
                original_name: &wav.name,
                size_bytes: i64::try_from(wav.bytes.len()).unwrap_or(i64::MAX),
                sha256: &sha_hex(&wav.bytes),
                storage_key: &file.key,
            },
            now,
        )
        .await
        .map_err(database)?;
    }
    sqlx::query(
        "INSERT INTO imports (id, owner_id, kind, state, files_digest, created_at, updated_at) \
         VALUES ($1, $2, 'test', 'preview', $3, $4, $4)",
    )
    .bind(import_id)
    .bind(user)
    .bind(digest)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(database)?;
    for (slot, (wav, file)) in audio.iter().zip(uploaded).enumerate() {
        sqlx::query(
            "INSERT INTO import_files (import_id, file_id, slot, audio_test, audio_part) \
             VALUES ($1, $2, $3, 1, $4)",
        )
        .bind(import_id)
        .bind(file.file_id)
        .bind(i32::try_from(slot + 1).unwrap_or(i32::MAX))
        .bind(wav.part)
        .execute(&mut *tx)
        .await
        .map_err(database)?;
    }
    let test_id = create_test(
        &mut tx,
        ctx,
        user,
        &NewTest {
            title,
            source_kind: SOURCE_KIND,
            test_set_id: None,
            number: None,
        },
    )
    .await
    .map_err(database)?;
    save_section_draft(
        &mut tx,
        ctx,
        user,
        test_id,
        Skill::Listening,
        Some(import_id),
        &content,
    )
    .await
    .map_err(|_| failed("the fixture does not make a valid Listening section"))?;
    tx.commit().await.map_err(database)?;

    let mut tx = pool.begin().await.map_err(database)?;
    let finished = complete(&mut tx, pool, env, user, import_id, VISIBILITY, true)
        .await
        .map_err(|_| failed("the test could not be finished"))?;
    tx.commit().await.map_err(database)?;
    if finished != [test_id] {
        return Err(failed("the test could not be finished"));
    }
    Ok(test_id)
}

async fn seed(
    args: &Args,
    config: &Config,
    objects: Option<Arc<dyn ObjectStore>>,
) -> Result<Uuid, Stop> {
    let test = read_json(&args.fixture_dir, "test.json")?;
    let answers = read_json(&args.fixture_dir, "answers.json")?;
    let audio = read_audio(&test, &args.audio_dir)?;
    let spoken = read_json(&args.fixture_dir, "transcripts.json")?;
    let content = section_content(&test, &answers, &spoken, &audio)?;
    let objects: Arc<dyn ObjectStore> = match objects {
        Some(store) => store,
        None => {
            let settings =
                resolve_s3(&config.s3).map_err(|error| Stop::Usage(error.to_string()))?;
            Arc::new(S3Store::new(&settings))
        }
    };
    let pool = connect(&config.database_url, Service::Content)
        .await
        .map_err(|_| failed("cannot connect to the database"))?;
    let uploaded = upload_audio(objects.as_ref(), args.user_id, &audio).await?;
    write_test(&pool, args.user_id, &args.title, content, &audio, &uploaded)
        .await
        .map_err(|stop| match stop {
            Stop::Failed(text) => {
                let keys: Vec<&str> = uploaded.iter().map(|item| item.key.as_str()).collect();
                failed(format!(
                    "{text}; objects already written: {}",
                    keys.join(", ")
                ))
            }
            other => other,
        })
}

async fn run_inner(
    args: &[String],
    env: &dyn Fn(&str) -> Option<String>,
    objects: Option<Arc<dyn ObjectStore>>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    let result = async {
        let args = parse_args(args)?;
        let config = local_config(env)?;
        seed(&args, &config, objects).await
    }
    .await;
    match result {
        Ok(test_id) => {
            let _ = writeln!(out, "test_id={test_id}");
            EXIT_DONE
        }
        Err(Stop::Usage(text) | Stop::Refused(text)) => {
            let _ = writeln!(err, "{text}");
            EXIT_REFUSED
        }
        Err(Stop::Failed(text)) => {
            let _ = writeln!(err, "{text}");
            EXIT_FAILED
        }
    }
}

/// Runs the command against the file store named by the environment.
pub async fn run(
    args: &[String],
    env: &dyn Fn(&str) -> Option<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    run_inner(args, env, None, out, err).await
}

/// Runs the command against a file store the caller made (tests).
pub async fn run_with_store(
    args: &[String],
    env: &dyn Fn(&str) -> Option<String>,
    objects: Arc<dyn ObjectStore>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    run_inner(args, env, Some(objects), out, err).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(data_bytes: u32, byte_rate: u32) -> Vec<u8> {
        let mut bytes = vec![0_u8; WAV_HEADER_BYTES];
        bytes[0..4].copy_from_slice(b"RIFF");
        bytes[8..12].copy_from_slice(b"WAVE");
        bytes[28..32].copy_from_slice(&byte_rate.to_le_bytes());
        bytes[40..44].copy_from_slice(&data_bytes.to_le_bytes());
        bytes
    }

    #[test]
    fn the_length_of_a_wav_file_is_read_from_its_header() {
        assert_eq!(wav_duration_ms(&wav(64_000, 32_000)), Some(2_000));
        assert_eq!(wav_duration_ms(&wav(1, 0)), None);
        assert_eq!(wav_duration_ms(b"RIFF"), None);
        assert_eq!(wav_duration_ms(&[0; 60]), None);
    }

    #[test]
    fn arguments_are_checked() {
        let args = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(parse_args(&args(&[])).is_err());
        assert!(
            parse_args(&args(&[
                "--user-id",
                "x",
                "--fixture-dir",
                "a",
                "--audio-dir",
                "b"
            ]))
            .is_err()
        );
        let ok = parse_args(&args(&[
            "--user-id",
            "0192f2a0-0000-7000-8000-000000000001",
            "--fixture-dir",
            "a",
            "--audio-dir",
            "b",
        ]));
        assert_eq!(ok.map(|a| a.title).ok().as_deref(), Some(DEFAULT_TITLE));
    }
}
