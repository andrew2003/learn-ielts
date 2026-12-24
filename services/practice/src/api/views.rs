//! The JSON the contract describes, built from rows.

use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::domain::clock::remaining_ms;
use crate::domain::practice::{self, Options};
use crate::domain::rules::{LEASE_GONE_AFTER_MS, RULES};
use crate::domain::snapshot::{PartInfo, Snapshot};
use crate::store::attempts::AttemptRow;
use crate::store::reveals::Revealed;
use crate::store::save::{Current, Rejected};

pub fn timestamp(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

/// The `practice` object: only for a practice attempt.
pub fn practice_info(row: &AttemptRow, revealed: &[Revealed]) -> Option<Value> {
    if row.mode != "practice" {
        return None;
    }
    let options = row
        .practice_options
        .as_ref()
        .map_or(Options::from_value(&Value::Null), |stored| {
            Options::from_value(&stored.0)
        });
    let mut body = json!({
        "reveal": options.reveal.as_str(),
        "revealed": revealed.iter().map(|item| item.to_value()).collect::<Vec<_>>(),
    });
    if let Some(map) = body.as_object_mut() {
        if let Some(timer) = options.timer_ms {
            map.insert("timer_ms".to_owned(), json!(timer));
        }
        if let Some(selection) = &row.selection {
            map.insert("selection".to_owned(), selection.0.clone());
        }
        if let Some(source) = row.retake_of {
            map.insert("retake_of".to_owned(), json!(source));
        }
    }
    Some(body)
}

/// `AttemptStatus`. It never carries the lease token. `revealed` is what the server already
/// told for a practice attempt (empty for an exam).
pub fn status(row: &AttemptRow, now: OffsetDateTime, revealed: &[Revealed]) -> Value {
    let gone =
        (now - row.lease_last_seen_at).whole_milliseconds() > i128::from(LEASE_GONE_AFTER_MS);
    let mut body = json!({
        "id": row.id,
        "version_id": row.version_id,
        "state": row.state,
        "mode": row.mode,
        "server_time": timestamp(now),
        "lease": {
            "device_name": row.lease_device_name,
            "claimed_at": timestamp(row.lease_claimed_at),
            "last_seen_at": timestamp(row.lease_last_seen_at),
            "possibly_gone": gone,
        },
        "interruptions": {
            "count": row.interruption_count,
            "total_ms": i32::try_from(row.interrupted_total_ms).unwrap_or(i32::MAX),
        },
        "flags": row.flags,
    });
    if let (Some(at), Some(map)) = (row.submitted_at, body.as_object_mut()) {
        map.insert("submitted_at".to_owned(), json!(timestamp(at)));
    }
    if let (Some(map), Some(left)) = (body.as_object_mut(), remaining(row, now)) {
        map.insert("remaining_ms".to_owned(), json!(left));
    }
    if let (Some(map), Some(position)) = (body.as_object_mut(), row.audio_pos_ms) {
        map.insert("audio_pos_ms".to_owned(), json!(position));
    }
    if let (Some(map), Some(info)) = (body.as_object_mut(), practice_info(row, revealed)) {
        map.insert("practice".to_owned(), info);
    }
    body
}

/// Time left: only while the exam runs or is paused (frozen at the start of the pause). On a
/// practice attempt it is the soft clock: it reaches zero and closes nothing; none without a
/// timer.
pub fn remaining(row: &AttemptRow, now: OffsetDateTime) -> Option<i32> {
    if row.state().is_submitted() {
        return None;
    }
    if row.mode == "practice" {
        let options = Options::from_value(&row.practice_options.as_ref()?.0);
        return Some(practice::remaining_ms(
            options.timer_ms?,
            row.started_at.unwrap_or(row.created_at),
            now,
        ));
    }
    let deadline = row.deadline_at?;
    let left = remaining_ms(deadline, row.interrupted_at, now);
    Some(i32::try_from(left).unwrap_or(i32::MAX))
}

/// `HeartbeatResult`.
pub fn heartbeat(row: &AttemptRow, now: OffsetDateTime) -> Value {
    let mut body = json!({
        "state": row.state,
        "server_time": timestamp(now),
        "flags": row.flags,
        "interruptions": {
            "count": row.interruption_count,
            "total_ms": i32::try_from(row.interrupted_total_ms).unwrap_or(i32::MAX),
        },
    });
    if let (Some(map), Some(left)) = (body.as_object_mut(), remaining(row, now)) {
        map.insert("remaining_ms".to_owned(), json!(left));
    }
    if let (Some(map), Some(position)) = (body.as_object_mut(), row.audio_pos_ms) {
        map.insert("audio_pos_ms".to_owned(), json!(position));
    }
    body
}

/// `AttemptCreated`: the status, the first lease token, the audio and the rules.
pub fn created(
    row: &AttemptRow,
    snapshot: &Snapshot,
    token: &str,
    now: OffsetDateTime,
    revealed: &[Revealed],
) -> Value {
    let mut body = status(row, now, revealed);
    if let Some(map) = body.as_object_mut() {
        map.insert("lease_token".to_owned(), json!(token));
        map.insert("audio".to_owned(), json!(snapshot.audio));
        map.insert("rules".to_owned(), json!(RULES));
    }
    body
}

/// `AttemptContent`: what the learner may see of the exam. No answers, no transcript.
pub fn content(row: &AttemptRow, snapshot: &Snapshot) -> Value {
    let mut body = json!({
        "attempt_id": row.id,
        "version_id": snapshot.version_id,
        "section_id": snapshot.section_id,
        "skill": snapshot.skill,
        "parts": snapshot.parts.iter().map(PartInfo::for_client).collect::<Vec<_>>(),
        "audio": snapshot.audio,
        "questions": snapshot.questions,
        "rules": RULES,
    });
    if let (Some(groups), Some(map)) = (&snapshot.question_groups, body.as_object_mut()) {
        map.insert("question_groups".to_owned(), json!(groups));
    }
    body
}

pub fn current(found: &Current) -> Value {
    json!({"question_id": found.question_id, "value": found.value, "seq": found.seq})
}

pub fn rejected(found: &Rejected) -> Value {
    let mut body = json!({"op_id": found.op_id, "reason": found.reason.code()});
    if let (Some(current_response), Some(map)) = (&found.current, body.as_object_mut()) {
        map.insert("current".to_owned(), current(current_response));
    }
    body
}
