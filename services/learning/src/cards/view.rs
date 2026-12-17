//! The contract `Card`, `CardSummary`, `Collocation` and `CollocationSummary` as JSON.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::store::cards::{CardRow, ContextRow, FieldRow, MemoryRow};
use crate::store::collocations::Collocation;
use crate::store::sentence_checks::Check;
use crate::vocab::card::{Field, stage};
use crate::vocab::collocation::Register;

fn time_of(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

fn memory_json(memory: &MemoryRow) -> Value {
    json!({
        "memory": memory.memory.as_str(),
        "enabled": memory.enabled,
        "due_at": memory.due_at.map(time_of),
        "reps": memory.reps,
        "lapses": memory.lapses,
    })
}

pub fn summary_json(card: &CardRow, memories: &[MemoryRow]) -> Value {
    json!({
        "id": card.id,
        "headword": card.headword,
        "pos": card.content.pos,
        "meaning": {"vi": card.content.meaning_vi, "en": card.content.meaning_en},
        "state": card.state,
        "stage": stage_of(memories),
        "needs_check": card.needs_check,
        "memories": memories.iter().map(memory_json).collect::<Vec<_>>(),
    })
}

fn context_json(context: &ContextRow) -> Value {
    let mut out = json!({
        "id": context.id,
        "sentence": context.sentence,
        "source_kind": context.source_kind,
        "section_id": context.section_id,
        "attempt_id": context.attempt_id,
        "created_at": time_of(context.created_at),
    });
    if let (Some(start), Some(end), Value::Object(map)) =
        (context.start_ms, context.end_ms, &mut out)
    {
        map.insert("start_ms".to_owned(), json!(start));
        map.insert("end_ms".to_owned(), json!(end));
    }
    out
}

fn stage_of(memories: &[MemoryRow]) -> &'static str {
    let stages: Vec<_> = memories
        .iter()
        .map(|memory| (memory.reps, memory.stability, memory.enabled))
        .collect();
    stage(&stages)
}

pub fn collocation_summary_json(found: &Collocation, memories: &[MemoryRow]) -> Value {
    json!({
        "id": found.id,
        "phrase": found.phrase,
        "pattern": found.pattern.as_str(),
        "meaning": {"vi": found.meaning_vi, "en": found.meaning_en},
        "topic": found.topic,
        "register": found.register.map(Register::as_str),
        "l1_match": found.l1_match.as_str(),
        "state": found.state,
        "stage": stage_of(memories),
        "step": found.step.as_str(),
        "source": found.source,
        "memories": memories.iter().map(memory_json).collect::<Vec<_>>(),
    })
}

pub fn collocation_json(
    found: &Collocation,
    memories: &[MemoryRow],
    contexts: &[ContextRow],
) -> Value {
    let mut out = collocation_summary_json(found, memories);
    let fields: Vec<Value> = found
        .revisions
        .iter()
        .map(|(field, revision)| json!({"field": field, "revision": revision}))
        .collect();
    let rest = json!({
        "wrong_pairing": found.wrong_pairing,
        "variants": found.variants,
        "note": found.note,
        "contexts": contexts.iter().map(context_json).collect::<Vec<_>>(),
        "fields": fields,
        "revision": found.revision,
        "created_at": time_of(found.created_at),
        "updated_at": time_of(found.updated_at),
    });
    if let (Value::Object(map), Value::Object(rest)) = (&mut out, rest) {
        map.extend(rest);
    }
    out
}

/// The `CollocationSentenceCheck` of the contract: always labelled as a model's answer.
pub fn sentence_check_json(check: &Check) -> Value {
    let mut out = json!({"sentence": check.sentence, "state": check.state, "label": "AI"});
    if let Some(said) = &check.verdict {
        out["verdict"] = json!(said.verdict);
        out["comment"] = json!({"vi": said.comment_vi, "en": said.comment_en});
        if let Some(suggestion) = &said.suggestion {
            out["suggestion"] = json!(suggestion);
        }
    }
    out
}

pub fn card_json(
    card: &CardRow,
    memories: &[MemoryRow],
    contexts: &[ContextRow],
    fields: &BTreeMap<Field, FieldRow>,
) -> Value {
    let mut out = summary_json(card, memories);
    let fields: Vec<Value> = fields
        .iter()
        .map(|(field, row)| {
            json!({
                "field": field.as_str(),
                "source": row.source.as_str(),
                "revision": row.revision,
                "can_restore": row.previous.is_some(),
            })
        })
        .collect();
    let content = &card.content;
    // Pictures and recorded pronunciations are not stored yet.
    let rest = json!({
        "ipa_uk": content.ipa_uk,
        "ipa_us": content.ipa_us,
        "word_family": content.word_family,
        "paraphrases": content.paraphrases,
        "collocations": content.collocations,
        "topic": content.topic,
        "cefr": content.cefr,
        "note": content.note,
        "image_url": null,
        "audio_uk_url": null,
        "audio_us_url": null,
        "contexts": contexts.iter().map(context_json).collect::<Vec<_>>(),
        "fields": fields,
        "cambridge_checked_at": card.cambridge_checked_at.map(time_of),
        "autofill": card.autofill,
        "revision": card.revision,
        "created_at": time_of(card.created_at),
        "updated_at": time_of(card.updated_at),
    });
    if let (Value::Object(map), Value::Object(rest)) = (&mut out, rest) {
        map.extend(rest);
    }
    out
}
