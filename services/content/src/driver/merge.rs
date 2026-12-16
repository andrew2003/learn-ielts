//! Putting audio, the book transcript and the evidence into a draft the owner may already have
//! edited. The merge replaces only what the machine made: the audio files, the transcripts of
//! source `book` or `stt`, and the evidence with its two flags. It never touches groups,
//! prompts, answers of any source, other flags, answer groups, audio edits or a `user`
//! transcript.

use std::collections::BTreeMap;

use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::domain::tree::{AudioFile, Embed, Evidence, Sentence, Transcript, TranscriptSource};
use crate::store::Ctx;

pub const FLAG_NEEDS_CHECK_EVIDENCE: &str = "NEEDS_CHECK_EVIDENCE";
const QUESTIONS_PER_PART: i64 = 10;

/// The audio of one part that was transcribed.
#[derive(Debug, Clone, PartialEq)]
pub struct SttPart {
    pub part: i32,
    pub file_id: Uuid,
    pub duration_ms: Option<i32>,
}

/// What `import.align` found for one sentence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aligned {
    pub start_ms: i32,
    pub end_ms: i32,
    pub match_ratio: f32,
    pub low_match: bool,
}

pub type AlignedParts = BTreeMap<i32, BTreeMap<i32, Aligned>>;

#[derive(Debug, Clone, PartialEq)]
pub struct EvidenceWrite {
    pub number: i32,
    pub evidence: Evidence,
    pub certain: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Merge {
    pub audio: Vec<AudioFile>,
    /// The video of the import, when it has one.
    pub embeds: Vec<Embed>,
    pub transcripts: Vec<Transcript>,
    pub evidence: Vec<EvidenceWrite>,
    /// Questions the transcript step could not find evidence for.
    pub missing: Vec<i32>,
}

fn small(value: &Value) -> Option<i32> {
    value.as_i64().and_then(|n| i32::try_from(n).ok())
}

fn marks(aligned: Option<&Aligned>, limit: Option<i32>) -> (Option<i32>, Option<i32>) {
    match aligned {
        Some(found)
            if !found.low_match
                && found.start_ms >= 0
                && found.start_ms < found.end_ms
                && limit.is_none_or(|limit| found.end_ms <= limit) =>
        {
            (Some(found.start_ms), Some(found.end_ms))
        }
        _ => (None, None),
    }
}

/// The part a Listening question belongs to.
pub fn part_of(number: i32) -> i32 {
    i32::try_from((i64::from(number) - 1) / QUESTIONS_PER_PART + 1).unwrap_or(1)
}

/// `printed` gives the printed page number of a page by its reading-order number.
pub fn build(
    transcript: Option<&Value>,
    stt: &[SttPart],
    aligned: &AlignedParts,
    printed: &dyn Fn(i64) -> Option<i32>,
) -> Merge {
    let limits: BTreeMap<i32, Option<i32>> = stt
        .iter()
        .map(|part| (part.part, part.duration_ms))
        .collect();
    let empty = BTreeMap::new();
    let audio = stt
        .iter()
        .map(|part| AudioFile {
            part: part.part,
            position: 1,
            file_id: part.file_id,
            duration_ms: part.duration_ms,
        })
        .collect();
    let mut transcripts = Vec::new();
    let Some(output) = transcript else {
        return Merge {
            audio,
            ..Merge::default()
        };
    };
    for part in output["parts"].as_array().into_iter().flatten() {
        let Some(number) = small(&part["part"]).filter(|n| (1..=4).contains(n)) else {
            continue;
        };
        let found = aligned.get(&number).unwrap_or(&empty);
        let limit = limits.get(&number).copied().flatten();
        let mut sentences: Vec<&Value> =
            part["sentences"].as_array().into_iter().flatten().collect();
        sentences.sort_by_key(|sentence| sentence["seq"].as_i64().unwrap_or(0));
        let sentences = sentences
            .into_iter()
            .map(|sentence| {
                let seq = small(&sentence["seq"]).unwrap_or(0);
                let (start_ms, end_ms) = marks(found.get(&seq), limit);
                Sentence {
                    text: sentence["text"].as_str().unwrap_or_default().to_owned(),
                    speaker: sentence["speaker"].as_str().map(str::to_owned),
                    start_ms,
                    end_ms,
                    underlined: sentence["underlined"].as_bool().unwrap_or(false),
                    words: Vec::new(),
                }
            })
            .collect();
        transcripts.push(Transcript {
            part: number,
            source: TranscriptSource::Book,
            revision: 1,
            sentences,
        });
    }
    let mut evidence = Vec::new();
    for item in output["evidence"].as_array().into_iter().flatten() {
        let Some(number) = small(&item["question"]) else {
            continue;
        };
        let part = part_of(number);
        let mut seqs: Vec<i32> = item["refs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|reference| small(&reference["part"]) == Some(part))
            .filter_map(|reference| small(&reference["seq"]))
            .collect();
        seqs.sort_unstable();
        seqs.dedup();
        let found = aligned.get(&part).unwrap_or(&empty);
        let limit = limits.get(&part).copied().flatten();
        let first = seqs.first().and_then(|seq| found.get(seq));
        let last = seqs.last().and_then(|seq| found.get(seq));
        let (start_ms, _) = marks(first, limit);
        let (_, end_ms) = marks(last, limit);
        let (start_ms, end_ms) = match (start_ms, end_ms) {
            (Some(start), Some(end)) if start < end => (Some(start), Some(end)),
            _ => (None, None),
        };
        let align_score = match (start_ms, first, last) {
            (Some(_), Some(first), Some(last)) => Some(first.match_ratio.min(last.match_ratio)),
            _ => None,
        };
        evidence.push(EvidenceWrite {
            number,
            evidence: Evidence {
                text: item["text"].as_str().unwrap_or_default().to_owned(),
                start_ms,
                end_ms,
                align_score,
                page_number: item["pdf_page"]
                    .as_i64()
                    .and_then(printed)
                    .filter(|page| *page >= 1),
                bbox: None,
                sentence_seqs: seqs,
            },
            certain: item["certain"].as_bool().unwrap_or(false),
        });
    }
    let missing = output["missing_evidence"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(small)
        .collect();
    Merge {
        audio,
        embeds: Vec::new(),
        transcripts,
        evidence,
        missing,
    }
}

/// Writes the merge into the draft `version_id`. Everything it does not name stays as it is.
pub async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    version_id: Uuid,
    merge: &Merge,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM section_audio WHERE section_version_id = $1")
        .bind(version_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM section_embeds WHERE section_version_id = $1")
        .bind(version_id)
        .execute(&mut **tx)
        .await?;
    for embed in &merge.embeds {
        sqlx::query(
            "INSERT INTO section_embeds (section_version_id, part, provider, video_id) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(version_id)
        .bind(embed.part)
        .bind(&embed.provider)
        .bind(&embed.video_id)
        .execute(&mut **tx)
        .await?;
    }
    for file in &merge.audio {
        sqlx::query(
            "INSERT INTO section_audio (section_version_id, part, position, file_id, duration_ms) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(version_id)
        .bind(file.part)
        .bind(file.position)
        .bind(file.file_id)
        .bind(file.duration_ms)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query(
        "DELETE FROM transcripts WHERE section_version_id = $1 AND source IN ('book', 'stt')",
    )
    .bind(version_id)
    .execute(&mut **tx)
    .await?;
    for transcript in &merge.transcripts {
        crate::store::tree::write_transcript(tx, ctx, version_id, transcript).await?;
    }
    sqlx::query(
        "DELETE FROM question_evidence WHERE question_id IN \
         (SELECT id FROM questions WHERE section_version_id = $1)",
    )
    .bind(version_id)
    .execute(&mut **tx)
    .await?;
    for write in &merge.evidence {
        let question: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM questions WHERE section_version_id = $1 AND number = $2",
        )
        .bind(version_id)
        .bind(write.number)
        .fetch_optional(&mut **tx)
        .await?;
        let Some(question) = question else { continue };
        let evidence = &write.evidence;
        sqlx::query(
            "INSERT INTO question_evidence (question_id, text, start_ms, end_ms, align_score, \
             page_number, bbox, sentence_seqs) VALUES ($1, $2, $3, $4, $5, $6, NULL, $7)",
        )
        .bind(question)
        .bind(&evidence.text)
        .bind(evidence.start_ms)
        .bind(evidence.end_ms)
        .bind(evidence.align_score)
        .bind(evidence.page_number)
        .bind(&evidence.sentence_seqs)
        .execute(&mut **tx)
        .await?;
        let flagged = if write.certain {
            "UPDATE questions SET flags = array_remove(flags, $2) WHERE id = $1"
        } else {
            "UPDATE questions SET flags = CASE WHEN $2 = ANY(flags) THEN flags \
             ELSE array_append(flags, $2) END WHERE id = $1"
        };
        sqlx::query(flagged)
            .bind(question)
            .bind(FLAG_NEEDS_CHECK_EVIDENCE)
            .execute(&mut **tx)
            .await?;
    }
    for number in &merge.missing {
        sqlx::query(
            "UPDATE questions SET flags = array_remove(flags, $3) \
             WHERE section_version_id = $1 AND number = $2",
        )
        .bind(version_id)
        .bind(number)
        .bind(FLAG_NEEDS_CHECK_EVIDENCE)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query("UPDATE section_versions SET revision = revision + 1 WHERE id = $1")
        .bind(version_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn transcript() -> Value {
        json!({
            "parts": [{"part": 1, "sentences": [
                {"seq": 1, "speaker": "A", "text": "Hello", "underlined": false, "margin_numbers": [], "pdf_page": 7},
                {"seq": 2, "speaker": "B", "text": "My name is Fennimore", "underlined": true, "margin_numbers": [1], "pdf_page": 7}]}],
            "evidence": [
                {"question": 1, "refs": [{"part": 1, "seq": 2}, {"part": 2, "seq": 1}], "text": "My name is Fennimore", "pdf_page": 7, "certain": false}],
            "missing_evidence": [2],
            "pages_failed": []
        })
    }

    #[test]
    fn f01_r17_evidence_takes_times_from_the_aligned_sentences_of_its_own_part() {
        let mut aligned = AlignedParts::new();
        aligned.entry(1).or_default().insert(
            2,
            Aligned {
                start_ms: 1000,
                end_ms: 2500,
                match_ratio: 0.9,
                low_match: false,
            },
        );
        let stt = [SttPart {
            part: 1,
            file_id: Uuid::now_v7(),
            duration_ms: Some(60_000),
        }];
        let merged = build(Some(&transcript()), &stt, &aligned, &|page| {
            Some(i32::try_from(page + 100).unwrap())
        });
        assert_eq!(merged.audio.len(), 1);
        assert_eq!(merged.transcripts[0].source, TranscriptSource::Book);
        assert_eq!(merged.transcripts[0].sentences[0].start_ms, None);
        assert_eq!(merged.transcripts[0].sentences[1].start_ms, Some(1000));
        let evidence = &merged.evidence[0];
        assert_eq!(evidence.evidence.sentence_seqs, [2]);
        assert_eq!(
            (evidence.evidence.start_ms, evidence.evidence.end_ms),
            (Some(1000), Some(2500))
        );
        assert_eq!(evidence.evidence.page_number, Some(107));
        assert!(!evidence.certain);
        assert_eq!(merged.missing, [2]);
    }

    #[test]
    fn f01_r09_a_low_match_sentence_keeps_its_text_and_has_no_times() {
        let mut aligned = AlignedParts::new();
        aligned.entry(1).or_default().insert(
            2,
            Aligned {
                start_ms: 1000,
                end_ms: 2500,
                match_ratio: 0.3,
                low_match: true,
            },
        );
        let merged = build(Some(&transcript()), &[], &aligned, &|_| None);
        let sentence = &merged.transcripts[0].sentences[1];
        assert_eq!(sentence.text, "My name is Fennimore");
        assert_eq!((sentence.start_ms, sentence.end_ms), (None, None));
        assert_eq!(merged.evidence[0].evidence.start_ms, None);
        assert!(merged.audio.is_empty());
    }

    #[test]
    fn f01_r17_times_past_the_end_of_the_audio_are_dropped() {
        let mut aligned = AlignedParts::new();
        aligned.entry(1).or_default().insert(
            2,
            Aligned {
                start_ms: 1000,
                end_ms: 99_000,
                match_ratio: 0.9,
                low_match: false,
            },
        );
        let stt = [SttPart {
            part: 1,
            file_id: Uuid::now_v7(),
            duration_ms: Some(60_000),
        }];
        let merged = build(Some(&transcript()), &stt, &aligned, &|_| None);
        assert_eq!(merged.transcripts[0].sentences[1].end_ms, None);
    }

    #[test]
    fn question_numbers_belong_to_parts_of_ten() {
        assert_eq!(
            [1, 10, 11, 20, 21, 31, 40].map(part_of),
            [1, 1, 2, 2, 3, 4, 4]
        );
    }
}
