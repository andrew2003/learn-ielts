//! What a word search reads: a fixed number of statements, whatever the number of tests.

use std::collections::{BTreeMap, HashMap};

use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::domain::tree::{
    AudioEdit, AudioFile, EditKind, SectionContent, Sentence, Transcript, TranscriptSource,
};

/// How many sections one search looks into.
const MAX_SECTIONS: i64 = 20;

/// Whose audio `$1` may search. Shared tests are added here, and nowhere else.
macro_rules! searchable {
    () => {
        "t.owner_id = $1 AND t.state = 'complete' AND t.deleted_at IS NULL \
         AND t.withdrawn_at IS NULL "
    };
}

pub(crate) use searchable;

/// From the versions `$2` to their tests, keeping only those `$1` may search.
macro_rules! of_versions {
    () => {
        concat!(
            "JOIN sections s ON s.id = v.section_id JOIN tests t ON t.id = s.test_id \
             WHERE v.id = ANY($2) AND ",
            searchable!()
        )
    };
}

#[derive(Debug, Clone, FromRow)]
pub struct Candidate {
    pub test_id: Uuid,
    pub test_title: String,
    pub section_id: Uuid,
    pub version_id: Uuid,
}

/// The newest complete version of the caller's Listening sections that have a sentence matching
/// the regex `pattern` in any transcript, in random order.
pub async fn candidates(
    pool: &PgPool,
    caller: Uuid,
    pattern: &str,
) -> Result<Vec<Candidate>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT t.id AS test_id, t.title AS test_title, s.id AS section_id, newest.id AS version_id \
         FROM tests t \
         JOIN sections s ON s.test_id = t.id AND s.skill = 'listening' \
         JOIN LATERAL (SELECT v.id FROM section_versions v \
                       WHERE v.section_id = s.id AND v.state = 'complete' \
                       ORDER BY v.number DESC LIMIT 1) newest ON true \
         WHERE ",
        searchable!(),
        "AND EXISTS (SELECT 1 FROM transcripts tr \
                     JOIN transcript_sentences ts ON ts.transcript_id = tr.id \
                     WHERE tr.section_version_id = newest.id \
                       AND translate(lower(ts.text), '’‘', '''''') ~ $2) \
         ORDER BY random() LIMIT $3"
    ))
    .bind(caller)
    .bind(pattern)
    .bind(MAX_SECTIONS)
    .fetch_all(pool)
    .await
}

/// The transcripts and audio of one version, without questions or words.
#[derive(Debug, Default)]
pub struct VersionAudio {
    pub content: SectionContent,
    pub transcript_ids: BTreeMap<(i32, TranscriptSource), Uuid>,
}

#[derive(Debug, Default)]
pub struct Material {
    pub versions: HashMap<Uuid, VersionAudio>,
    /// The object key of every audio file that is still there.
    pub keys: HashMap<Uuid, String>,
}

#[derive(FromRow)]
struct TranscriptRow {
    id: Uuid,
    version_id: Uuid,
    part: i32,
    source: String,
    revision: i32,
}

#[derive(FromRow)]
struct SentenceRow {
    transcript_id: Uuid,
    text: String,
    start_ms: Option<i32>,
    end_ms: Option<i32>,
}

#[derive(FromRow)]
struct AudioRow {
    version_id: Uuid,
    part: i32,
    position: i32,
    file_id: Uuid,
    duration_ms: Option<i32>,
    storage_key: Option<String>,
}

#[derive(FromRow)]
struct EditRow {
    version_id: Uuid,
    part: i32,
    seq: i32,
    kind: String,
    start_ms: Option<i32>,
    end_ms: Option<i32>,
    at_ms: Option<i32>,
    duration_ms: Option<i32>,
    undone: bool,
}

/// Four statements for all the versions together. Embedded videos are not read: a part without an
/// audio file has nothing to play.
pub async fn material(
    pool: &PgPool,
    caller: Uuid,
    version_ids: &[Uuid],
) -> Result<Material, sqlx::Error> {
    let heads: Vec<TranscriptRow> = sqlx::query_as(concat!(
        "SELECT tr.id, v.id AS version_id, tr.part, tr.source, tr.revision FROM transcripts tr \
         JOIN section_versions v ON v.id = tr.section_version_id ",
        of_versions!()
    ))
    .bind(caller)
    .bind(version_ids)
    .fetch_all(pool)
    .await?;
    let rows: Vec<SentenceRow> = sqlx::query_as(concat!(
        "SELECT ts.transcript_id, ts.text, ts.start_ms, ts.end_ms FROM transcript_sentences ts \
         JOIN transcripts tr ON tr.id = ts.transcript_id \
         JOIN section_versions v ON v.id = tr.section_version_id ",
        of_versions!(),
        "ORDER BY ts.transcript_id, ts.seq"
    ))
    .bind(caller)
    .bind(version_ids)
    .fetch_all(pool)
    .await?;
    let audio: Vec<AudioRow> = sqlx::query_as(concat!(
        "SELECT v.id AS version_id, a.part, a.position, a.file_id, a.duration_ms, f.storage_key \
         FROM section_audio a \
         JOIN section_versions v ON v.id = a.section_version_id \
         LEFT JOIN files f ON f.id = a.file_id AND f.owner_id = $1 AND f.deleted_at IS NULL ",
        of_versions!(),
        "ORDER BY a.part, a.position"
    ))
    .bind(caller)
    .bind(version_ids)
    .fetch_all(pool)
    .await?;
    let edits: Vec<EditRow> = sqlx::query_as(concat!(
        "SELECT v.id AS version_id, e.part, e.seq, e.kind, e.start_ms, e.end_ms, e.at_ms, \
         e.duration_ms, e.undone_at IS NOT NULL AS undone FROM audio_edits e \
         JOIN section_versions v ON v.id = e.section_version_id ",
        of_versions!(),
        "ORDER BY e.part, e.seq"
    ))
    .bind(caller)
    .bind(version_ids)
    .fetch_all(pool)
    .await?;

    let mut sentences: HashMap<Uuid, Vec<Sentence>> = HashMap::new();
    for row in rows {
        sentences
            .entry(row.transcript_id)
            .or_default()
            .push(Sentence {
                text: row.text,
                speaker: None,
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                underlined: false,
                words: Vec::new(),
            });
    }
    let mut material = Material::default();
    for head in heads {
        let Some(source) = TranscriptSource::parse(&head.source) else {
            continue;
        };
        let version = material.versions.entry(head.version_id).or_default();
        version.transcript_ids.insert((head.part, source), head.id);
        version.content.transcripts.push(Transcript {
            part: head.part,
            source,
            revision: head.revision,
            sentences: sentences.remove(&head.id).unwrap_or_default(),
        });
    }
    for row in audio {
        if let Some(key) = row.storage_key {
            material.keys.insert(row.file_id, key);
        }
        let version = material.versions.entry(row.version_id).or_default();
        version.content.audio.push(AudioFile {
            part: row.part,
            position: row.position,
            file_id: row.file_id,
            duration_ms: row.duration_ms,
        });
    }
    for row in edits {
        let kind = EditKind::parse(&row.kind)
            .ok_or_else(|| sqlx::Error::Decode("unknown edit kind value in the database".into()))?;
        let version = material.versions.entry(row.version_id).or_default();
        version.content.audio_edits.push(AudioEdit {
            part: row.part,
            seq: row.seq,
            kind,
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            at_ms: row.at_ms,
            duration_ms: row.duration_ms,
            undone: row.undone,
        });
    }
    Ok(material)
}
