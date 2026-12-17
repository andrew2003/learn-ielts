//! The imported open dictionaries. No learner data: nothing here carries a `user_id`.

use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::dictionary::lookup::{Candidate, StoredEntry};
use crate::dictionary::{Entry, Link, LinkKind, Sense, Source, cefr, part_of_speech};
use crate::vocab::headword_key;

/// Rows in one statement: a statement takes at most 65535 values.
const ROWS_PER_STATEMENT: usize = 1000;

/// A Vietnamese word of a meaning, pointing at the English word that has it.
#[derive(Debug, Clone)]
pub struct ViTerm {
    pub vi_key: String,
    pub vi_plain: String,
    pub english_key: String,
}

/// Empties a source before its new content is written, in the same transaction. Two imports of
/// one source run one after the other.
pub async fn clear(tx: &mut Transaction<'_, Postgres>, source: Source) -> Result<(), StoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('learning.dictionary'), hashtext($1))")
        .bind(source.as_str())
        .execute(&mut **tx)
        .await?;
    // The senses go with their entries.
    for statement in [
        "DELETE FROM dictionary_entries WHERE source = $1",
        "DELETE FROM dictionary_links WHERE source = $1",
        "DELETE FROM dictionary_vi_terms WHERE source = $1",
    ] {
        sqlx::query(statement)
            .bind(source.as_str())
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Writes one batch. Rows that are already there in this import are left out.
pub async fn add(
    tx: &mut Transaction<'_, Postgres>,
    source: Source,
    entries: &[(Uuid, Entry)],
    links: &[Link],
    terms: &[ViTerm],
) -> Result<(), StoreError> {
    for chunk in entries.chunks(ROWS_PER_STATEMENT) {
        let mut query = QueryBuilder::new(
            "INSERT INTO dictionary_entries (id, source, headword, headword_key, pos, ipa_uk, \
             ipa_us, word_family, cefr) ",
        );
        query.push_values(chunk, |mut row, (id, entry)| {
            row.push_bind(*id)
                .push_bind(source.as_str())
                .push_bind(entry.headword.as_str())
                .push_bind(headword_key(&entry.headword))
                .push_bind(entry.pos)
                .push_bind(entry.ipa_uk.as_deref())
                .push_bind(entry.ipa_us.as_deref())
                .push_bind(entry.word_family.as_slice())
                .push_bind(entry.cefr);
        });
        query.build().execute(&mut **tx).await?;
    }

    let senses: Vec<(Uuid, i16, &Sense)> = entries
        .iter()
        .flat_map(|(entry_id, entry)| {
            (0..)
                .zip(&entry.senses)
                .map(move |(rank, sense)| (*entry_id, rank, sense))
        })
        .collect();
    for chunk in senses.chunks(ROWS_PER_STATEMENT) {
        let mut query = QueryBuilder::new(
            "INSERT INTO dictionary_senses (id, entry_id, rank, meaning_en, meaning_vi, \
             examples) ",
        );
        query.push_values(chunk, |mut row, (entry_id, rank, sense)| {
            row.push_bind(sense.id)
                .push_bind(*entry_id)
                .push_bind(*rank)
                .push_bind(sense.meaning_en.as_deref())
                .push_bind(sense.meaning_vi.as_deref())
                .push_bind(sense.examples.as_slice());
        });
        query.push(" ON CONFLICT (id) DO NOTHING");
        query.build().execute(&mut **tx).await?;
    }

    for chunk in links.chunks(ROWS_PER_STATEMENT) {
        let mut query =
            QueryBuilder::new("INSERT INTO dictionary_links (source, from_key, to_key, kind) ");
        query.push_values(chunk, |mut row, link| {
            row.push_bind(source.as_str())
                .push_bind(link.from_key.as_str())
                .push_bind(link.to_key.as_str())
                .push_bind(link.kind.as_str());
        });
        query.push(" ON CONFLICT DO NOTHING");
        query.build().execute(&mut **tx).await?;
    }

    for chunk in terms.chunks(ROWS_PER_STATEMENT) {
        let mut query = QueryBuilder::new(
            "INSERT INTO dictionary_vi_terms (source, vi_key, vi_plain, english_key) ",
        );
        query.push_values(chunk, |mut row, term| {
            row.push_bind(source.as_str())
                .push_bind(term.vi_key.as_str())
                .push_bind(term.vi_plain.as_str())
                .push_bind(term.english_key.as_str());
        });
        query.push(" ON CONFLICT DO NOTHING");
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

/// Where the forms and spellings of these words lead, as `(from, to, kind)`.
pub async fn links_of(
    conn: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<(String, String, LinkKind)>, StoreError> {
    let rows = sqlx::query(
        "SELECT DISTINCT from_key, kind, to_key FROM dictionary_links WHERE from_key = ANY($1) \
         ORDER BY from_key, kind, to_key",
    )
    .bind(keys)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            Ok((
                row.try_get("from_key")?,
                row.try_get("to_key")?,
                LinkKind::parse(&kind).ok_or(StoreError::Corrupt)?,
            ))
        })
        .collect()
}

/// The entries of these words with their senses, in the order they were imported. One
/// statement, so that an import running meanwhile cannot mix old entries with new senses.
pub async fn entries_of(
    conn: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<StoredEntry>, StoreError> {
    let rows = sqlx::query(
        "SELECT e.id AS entry_id, e.source, e.headword, e.headword_key, e.pos, e.ipa_uk, \
         e.ipa_us, e.word_family, e.cefr, s.id AS sense_id, s.meaning_en, s.meaning_vi, \
         s.examples \
         FROM dictionary_entries e LEFT JOIN dictionary_senses s ON s.entry_id = e.id \
         WHERE e.headword_key = ANY($1) ORDER BY e.id, s.rank",
    )
    .bind(keys)
    .fetch_all(&mut *conn)
    .await?;
    let mut entries: Vec<StoredEntry> = Vec::new();
    let mut last: Option<Uuid> = None;
    for row in rows {
        let entry_id: Uuid = row.try_get("entry_id")?;
        if last != Some(entry_id) {
            last = Some(entry_id);
            let pos: String = row.try_get("pos")?;
            let cefr: Option<String> = row.try_get("cefr")?;
            let headword: String = row.try_get("headword")?;
            let mut entry = Entry::bare(&headword, part_of_speech(&pos).unwrap_or("other"));
            entry.ipa_uk = row.try_get("ipa_uk")?;
            entry.ipa_us = row.try_get("ipa_us")?;
            entry.word_family = row.try_get("word_family")?;
            entry.cefr = cefr::LEVELS
                .into_iter()
                .find(|level| cefr.as_deref() == Some(*level));
            entries.push(StoredEntry {
                source: source_of(row.try_get("source")?)?,
                headword_key: row.try_get("headword_key")?,
                entry,
            });
        }
        let sense_id: Option<Uuid> = row.try_get("sense_id")?;
        if let (Some(id), Some(stored)) = (sense_id, entries.last_mut()) {
            stored.entry.senses.push(Sense {
                id,
                meaning_en: row.try_get("meaning_en")?,
                meaning_vi: row.try_get("meaning_vi")?,
                examples: row.try_get("examples")?,
            });
        }
    }
    Ok(entries)
}

fn source_of(name: &str) -> Result<Source, StoreError> {
    Source::parse(name).ok_or(StoreError::Corrupt)
}

fn candidates(rows: &[PgRow]) -> Result<Vec<Candidate>, StoreError> {
    rows.iter()
        .map(|row| {
            let sources: Vec<String> = row.try_get("sources")?;
            Ok(Candidate {
                key: row.try_get("key")?,
                word: row.try_get("word")?,
                senses: row.try_get("senses")?,
                sources: sources
                    .iter()
                    .map(|source| source_of(source))
                    .collect::<Result<_, _>>()?,
            })
        })
        .collect()
}

/// The English words of the Vietnamese terms that `column` matches, the ones with more
/// meanings first. The word is shown as stored, in lower case when both cases exist.
macro_rules! meant_by {
    ($column:literal) => {
        concat!(
            "SELECT t.english_key AS key, \
             COALESCE((SELECT max(e.headword COLLATE \"C\") FROM dictionary_entries e \
             WHERE e.headword_key = t.english_key), t.english_key) AS word, \
             (SELECT count(*) FROM dictionary_entries e \
             JOIN dictionary_senses s ON s.entry_id = e.id \
             WHERE e.headword_key = t.english_key) AS senses, \
             array_agg(DISTINCT t.source) AS sources \
             FROM dictionary_vi_terms t WHERE t.",
            $column,
            " = $1 GROUP BY t.english_key ORDER BY senses DESC, t.english_key LIMIT $2"
        )
    };
}

/// The English words for Vietnamese typed with its marks.
pub async fn meant_by(
    pool: &PgPool,
    vi_key: &str,
    limit: usize,
) -> Result<Vec<Candidate>, StoreError> {
    let rows = sqlx::query(meant_by!("vi_key"))
        .bind(vi_key)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(pool)
        .await?;
    candidates(&rows)
}

/// The English words for Vietnamese typed without marks: every marked variant counts.
pub async fn meant_by_unmarked(
    pool: &PgPool,
    vi_plain: &str,
    limit: usize,
) -> Result<Vec<Candidate>, StoreError> {
    let rows = sqlx::query(meant_by!("vi_plain"))
        .bind(vi_plain)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(pool)
        .await?;
    candidates(&rows)
}

/// When a source was last imported.
pub async fn latest_import(pool: &PgPool) -> Result<Option<OffsetDateTime>, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT max(imported_at) FROM dictionary_sources")
            .fetch_one(pool)
            .await?,
    )
}

/// The words a misspelling may mean: those with a Vietnamese meaning or a CEFR level.
pub async fn spelling_candidates(pool: &PgPool) -> Result<Vec<Candidate>, StoreError> {
    let rows = sqlx::query(
        "SELECT e.headword_key AS key, max(e.headword COLLATE \"C\") AS word, \
         count(s.id) AS senses, \
         array_agg(DISTINCT e.source) FILTER (WHERE e.source <> 'cmudict') AS sources \
         FROM dictionary_entries e LEFT JOIN dictionary_senses s ON s.entry_id = e.id \
         GROUP BY e.headword_key \
         HAVING bool_or(s.meaning_vi IS NOT NULL) OR bool_or(e.cefr IS NOT NULL)",
    )
    .fetch_all(pool)
    .await?;
    candidates(&rows)
}

/// The words that a CEFR list gives a level.
pub async fn leveled_keys(conn: &mut PgConnection) -> Result<Vec<String>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT headword_key FROM dictionary_entries WHERE cefr IS NOT NULL",
    )
    .fetch_all(conn)
    .await?)
}

/// Records what this import of the source held.
pub async fn finish(
    tx: &mut Transaction<'_, Postgres>,
    source: Source,
    imported_at: OffsetDateTime,
    entries: u64,
    skipped: u64,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO dictionary_sources (source, imported_at, entries, skipped) \
         VALUES ($1, $2, $3, $4) ON CONFLICT (source) DO UPDATE \
         SET imported_at = excluded.imported_at, entries = excluded.entries, \
         skipped = excluded.skipped",
    )
    .bind(source.as_str())
    .bind(imported_at)
    .bind(i64::try_from(entries).unwrap_or(i64::MAX))
    .bind(i64::try_from(skipped).unwrap_or(i64::MAX))
    .execute(&mut **tx)
    .await?;
    Ok(())
}
