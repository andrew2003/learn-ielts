//! The draft as the model sees it, and what a proposal of the model may change (F01-R07).
//! A proposal is applied only to a draft, only to a question that still reads as it did, and only
//! when the question has no answer from the book or from a person. Nothing here is logged: the
//! rows hold transcript text and answers.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use super::Ctx;
use super::tree::{AnswerWrite, insert_answer};
use crate::domain::answer_suggest::{
    MAX_SENTENCE_CHARS, MAX_SENTENCES_PER_PART, Proposal, evidence_of,
};
use crate::domain::answers::Source;
use crate::domain::canon::hex;
use crate::domain::hints::SOURCE_ORDER;
use crate::domain::snapshot::clean_options;
use crate::domain::transcript::sentence_id;
use crate::domain::tree::TranscriptSource;

const MAX_PROMPT_CHARS: usize = 1000;

#[derive(Debug, Clone)]
pub struct DraftSentence {
    pub id: Uuid,
    pub seq: i32,
    pub text: String,
    pub start_ms: Option<i32>,
    pub end_ms: Option<i32>,
}

type SentenceRow = (i32, String, Uuid, i32, String, Option<i32>, Option<i32>);

/// Per part the sentences of the first source of `SOURCE_ORDER` that has one.
pub async fn best_sentences(
    conn: &mut PgConnection,
    version_id: Uuid,
) -> Result<BTreeMap<i32, Vec<DraftSentence>>, sqlx::Error> {
    let rows: Vec<SentenceRow> = sqlx::query_as(
        "SELECT t.part, t.source, t.id, s.seq, s.text, s.start_ms, s.end_ms \
         FROM transcripts t JOIN transcript_sentences s ON s.transcript_id = t.id \
         WHERE t.section_version_id = $1 ORDER BY t.part, s.seq",
    )
    .bind(version_id)
    .fetch_all(conn)
    .await?;
    let mut by_part: BTreeMap<i32, BTreeMap<TranscriptSource, Vec<DraftSentence>>> =
        BTreeMap::new();
    for (part, source, transcript, seq, text, start_ms, end_ms) in rows {
        let Some(source) = TranscriptSource::parse(&source) else {
            continue;
        };
        by_part
            .entry(part)
            .or_default()
            .entry(source)
            .or_default()
            .push(DraftSentence {
                id: sentence_id(transcript, seq),
                seq,
                text,
                start_ms,
                end_ms,
            });
    }
    Ok(by_part
        .into_iter()
        .filter_map(|(part, mut sources)| {
            SOURCE_ORDER
                .iter()
                .find_map(|source| sources.remove(source))
                .map(|found| (part, found))
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct QuestionRow {
    number: i32,
    part: i32,
    position: i32,
    question_type: String,
    prompt: String,
    question_hash: Vec<u8>,
    body: Value,
    group_options: Option<Value>,
}

/// The questions that have no answer from the book or from a person, in number order.
async fn unanswered(
    conn: &mut PgConnection,
    version_id: Uuid,
) -> Result<Vec<QuestionRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT q.number, q.part, g.position, q.question_type, q.prompt, q.question_hash, q.body, \
                g.options AS group_options \
         FROM questions q JOIN question_groups g ON g.id = q.group_id \
         WHERE q.section_version_id = $1 \
           AND NOT EXISTS (SELECT 1 FROM answers a WHERE a.question_id = q.id \
                           AND a.superseded_at IS NULL AND a.source IN ('original', 'user')) \
           AND NOT EXISTS (SELECT 1 FROM answer_groups ag \
                           WHERE ag.section_version_id = q.section_version_id AND q.number = ANY(ag.questions)) \
         ORDER BY q.number",
    )
    .bind(version_id)
    .fetch_all(conn)
    .await
}

/// Whether a job is worth asking for: some question has no answer and the draft has a transcript.
pub async fn worth_asking(conn: &mut PgConnection, version_id: Uuid) -> Result<bool, sqlx::Error> {
    if unanswered(&mut *conn, version_id).await?.is_empty() {
        return Ok(false);
    }
    Ok(!best_sentences(conn, version_id).await?.is_empty())
}

fn cut(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// What `import.answer_suggest` reads: the sentences and the unanswered questions. No answer and
/// no correct letter is in it. `only` keeps those question numbers (all when empty).
pub async fn material(
    conn: &mut PgConnection,
    version_id: Uuid,
    revision: i32,
    only: &[i32],
) -> Result<Value, sqlx::Error> {
    let parts: Vec<Value> = best_sentences(&mut *conn, version_id)
        .await?
        .into_iter()
        .map(|(part, sentences)| {
            json!({
                "part": part,
                "sentences": sentences.iter().take(MAX_SENTENCES_PER_PART).map(|s| json!({
                    "id": s.id,
                    "text": cut(&s.text, MAX_SENTENCE_CHARS),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let questions: Vec<Value> = unanswered(conn, version_id)
        .await?
        .into_iter()
        .filter(|row| only.is_empty() || only.contains(&row.number))
        .map(|row| {
            let options = clean_options(row.body.get("options"))
                .or_else(|| clean_options(row.group_options.as_ref()))
                .unwrap_or_default();
            json!({
                "number": row.number,
                "part": row.part,
                "group": row.position,
                "type": row.question_type,
                "prompt": cut(&row.prompt, MAX_PROMPT_CHARS),
                "question_hash": hex(&row.question_hash),
                "options": options.iter().map(|o| json!({"letter": o.letter, "text": o.text})).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({"draft_revision": revision, "parts": parts, "questions": questions}))
}

/// What a result changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Applied {
    pub answers: usize,
    pub evidence: usize,
    pub dropped: usize,
}

/// Writes the proposals that still fit the draft, in the caller's transaction. Returns what was
/// written; the revision of the draft goes up by one when something was.
pub async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    proposals: &[Proposal],
) -> Result<Applied, sqlx::Error> {
    let state: Option<String> =
        sqlx::query_scalar("SELECT state FROM section_versions WHERE id = $1 FOR UPDATE")
            .bind(version_id)
            .fetch_optional(&mut **tx)
            .await?;
    let mut applied = Applied::default();
    if state.as_deref() != Some("draft") {
        applied.dropped = proposals.len();
        return Ok(applied);
    }
    let sentences = best_sentences(tx, version_id).await?;
    for proposal in proposals {
        let question: Option<(Uuid, i32, Vec<u8>)> = sqlx::query_as(
            "SELECT id, part, question_hash FROM questions \
             WHERE section_version_id = $1 AND number = $2 FOR UPDATE",
        )
        .bind(version_id)
        .bind(proposal.number)
        .fetch_optional(&mut **tx)
        .await?;
        let Some((question, part, hash)) = question else {
            applied.dropped += 1;
            continue;
        };
        let evidence: Option<Vec<&DraftSentence>> = proposal
            .sentence_ids
            .iter()
            .map(|id| {
                sentences
                    .get(&part)
                    .and_then(|list| list.iter().find(|s| s.id == *id))
            })
            .collect();
        let answered: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM answers WHERE question_id = $1 AND superseded_at IS NULL \
             AND source IN ('original', 'user')) \
             OR EXISTS (SELECT 1 FROM answer_groups WHERE section_version_id = $2 AND $3 = ANY(questions))",
        )
        .bind(question)
        .bind(version_id)
        .bind(proposal.number)
        .fetch_one(&mut **tx)
        .await?;
        let Some(evidence) = evidence.filter(|_| !answered && hex(&hash) == proposal.question_hash)
        else {
            applied.dropped += 1;
            continue;
        };
        sqlx::query(
            "UPDATE answers SET superseded_at = $2 \
             WHERE question_id = $1 AND source = 'ai' AND superseded_at IS NULL",
        )
        .bind(question)
        .bind(ctx.now)
        .execute(&mut **tx)
        .await?;
        let accepted = [proposal.answer.clone()];
        insert_answer(
            tx,
            ctx,
            question,
            &AnswerWrite {
                source: Source::Ai,
                accepted: &accepted,
                note: None,
                created_by: None,
                answer_group_id: None,
            },
        )
        .await?;
        applied.answers += 1;
        let has_evidence: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM question_evidence WHERE question_id = $1)",
        )
        .bind(question)
        .fetch_one(&mut **tx)
        .await?;
        if !has_evidence {
            let texts: Vec<(String, Option<i32>, Option<i32>)> = evidence
                .iter()
                .map(|s| (s.text.clone(), s.start_ms, s.end_ms))
                .collect();
            let (text, span) = evidence_of(&texts);
            let mut seqs: Vec<i32> = evidence.iter().map(|s| s.seq).collect();
            seqs.sort_unstable();
            seqs.dedup();
            sqlx::query(
                "INSERT INTO question_evidence (question_id, text, start_ms, end_ms, align_score, \
                 page_number, bbox, sentence_seqs) VALUES ($1, $2, $3, $4, NULL, NULL, NULL, $5)",
            )
            .bind(question)
            .bind(cut(&text, 2000))
            .bind(span.map(|(start, _)| start))
            .bind(span.map(|(_, end)| end))
            .bind(&seqs)
            .execute(&mut **tx)
            .await?;
            applied.evidence += 1;
        }
    }
    if applied.answers > 0 {
        sqlx::query("UPDATE section_versions SET revision = revision + 1 WHERE id = $1")
            .bind(version_id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(applied)
}

/// Warnings about the import of a draft that the draft itself does not show: files left out
/// (finishing needs a confirmation), the job that proposes answers failed, and photographed pages
/// whose orientation could not be told. The last two never stop the owner from finishing.
pub async fn import_hints(
    conn: &mut PgConnection,
    version_id: Uuid,
) -> Result<Vec<crate::domain::preview::Warning>, sqlx::Error> {
    use crate::domain::preview::Warning;
    let import: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT import_id FROM section_versions WHERE id = $1")
            .bind(version_id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some(import_id) = import.flatten() else {
        return Ok(Vec::new());
    };
    let latest: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT state, code FROM import_jobs WHERE import_id = $1 AND kind = $2 \
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(import_id)
    .bind(crate::domain::answer_suggest::KIND)
    .fetch_optional(&mut *conn)
    .await?;
    let mut hints = Vec::new();
    if latest.is_some_and(|(state, code)| {
        state == "failed" && code.as_deref() != Some("IMPORT_COMPLETED")
    }) {
        hints.push(Warning::hint("AI_ANSWERS_UNAVAILABLE", None));
    }
    let pages: Vec<i32> = sqlx::query_scalar(
        "SELECT p.pdf_page FROM import_pages p \
         JOIN import_files f ON f.import_id = p.import_id AND f.file_id = p.file_id \
         WHERE p.import_id = $1 AND p.rotation_unsure ORDER BY f.slot, p.pdf_page",
    )
    .bind(import_id)
    .fetch_all(&mut *conn)
    .await?;
    hints.extend(
        pages
            .into_iter()
            .map(|page| Warning::hint("PAGE_ROTATION_UNSURE", Some(page))),
    );
    let rejected: Vec<(Option<i32>, Option<i32>)> = sqlx::query_as(
        "SELECT problem_part, problem_page FROM import_files \
         WHERE import_id = $1 AND rejected_at IS NOT NULL ORDER BY slot",
    )
    .bind(import_id)
    .fetch_all(conn)
    .await?;
    hints.extend(
        rejected
            .into_iter()
            .map(|(part, page)| Warning::rejected(part, page)),
    );
    Ok(hints)
}
