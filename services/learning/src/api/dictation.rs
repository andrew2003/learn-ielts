//! `POST /api/v1/listening/dictations`: saves the score of one dictated sentence and says
//! where the level goes next. The typed text is the learner's own and is never logged.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::body::{FieldReader, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::reply::{Reply, require_key};
use crate::app::AppState;
use crate::content::ContentError;
use crate::dictation::Level;
use crate::store::dictation::{NewResult, save};

const RETRY_AFTER_SECONDS: u64 = 5;
const MAX_INPUT_CHARS: usize = 500;
const MAX_WORDS: i64 = 10_000;
const RATIO_SLACK: f64 = 0.01;

const FIELDS: [&str; 8] = [
    "op_id",
    "section_id",
    "sentence_id",
    "level",
    "input",
    "score",
    "hints_used",
    "duration_ms",
];
const SCORE_FIELDS: [&str; 7] = [
    "total",
    "correct",
    "missing",
    "extra",
    "misspelled",
    "wrong_form",
    "ratio",
];

fn uuid_field(reader: &mut FieldReader, map: &Map<String, Value>, field: &str) -> Option<Uuid> {
    let text = reader.string(map, field)?;
    let parsed = Uuid::parse_str(text).ok();
    if parsed.is_none() {
        reader.invalid(field);
    }
    parsed
}

fn count(
    reader: &mut FieldReader,
    map: &Map<String, Value>,
    name: &str,
    field: &str,
    min: i64,
    max: i64,
) -> Option<i16> {
    let value = reader.integer(map, field)?;
    match i16::try_from(value) {
        Ok(number) if (min..=max).contains(&value) => Some(number),
        _ => {
            reader.invalid(name);
            None
        }
    }
}

struct Score {
    total: i16,
    correct: i16,
    missing: i16,
    misspelled: i16,
    extra: i16,
    wrong_form: i16,
    ratio: f64,
}

fn parse_score(reader: &mut FieldReader, body: &Map<String, Value>) -> Option<Score> {
    let map = reader.object(body, "score", &SCORE_FIELDS)?;
    let total = count(reader, map, "score.total", "total", 1, MAX_WORDS);
    let correct = count(reader, map, "score.correct", "correct", 0, MAX_WORDS);
    let missing = count(reader, map, "score.missing", "missing", 0, MAX_WORDS);
    let extra = count(reader, map, "score.extra", "extra", 0, MAX_WORDS);
    let misspelled = count(reader, map, "score.misspelled", "misspelled", 0, MAX_WORDS);
    let wrong_form = count(reader, map, "score.wrong_form", "wrong_form", 0, MAX_WORDS);
    let ratio = match map.get("ratio") {
        None => {
            reader.extend(vec![FieldError::new("score.ratio", "REQUIRED")]);
            None
        }
        Some(value) => match value.as_f64() {
            Some(ratio) if (0.0..=1.0).contains(&ratio) => Some(ratio),
            _ => {
                reader.invalid("score.ratio");
                None
            }
        },
    };
    let (total, correct, missing, extra, misspelled, wrong_form, ratio) = (
        total?,
        correct?,
        missing?,
        extra?,
        misspelled?,
        wrong_form?,
        ratio?,
    );
    let parts =
        i64::from(correct) + i64::from(missing) + i64::from(misspelled) + i64::from(wrong_form);
    if parts > i64::from(total)
        || (ratio - f64::from(correct) / f64::from(total)).abs() > RATIO_SLACK
    {
        reader.extend(vec![FieldError::new("score", "INCONSISTENT")]);
        return None;
    }
    Some(Score {
        total,
        correct,
        missing,
        misspelled,
        extra,
        wrong_form,
        ratio,
    })
}

struct Request {
    result: NewResult,
}

fn parse(bytes: &[u8]) -> ApiResult<Request> {
    let body = parse_object(bytes, &FIELDS)?;
    let mut reader = FieldReader::new();
    let op_id = uuid_field(&mut reader, &body, "op_id");
    let section_id = uuid_field(&mut reader, &body, "section_id");
    let sentence_id = uuid_field(&mut reader, &body, "sentence_id");
    let level = reader.string(&body, "level").and_then(|text| {
        let level = Level::parse(text);
        if level.is_none() {
            reader.invalid("level");
        }
        level
    });
    let input = reader.string(&body, "input").and_then(|text| {
        if text.chars().count() > MAX_INPUT_CHARS {
            reader.invalid("input");
            None
        } else {
            Some(text.to_owned())
        }
    });
    let score = parse_score(&mut reader, &body);
    let hints_used = count(&mut reader, &body, "hints_used", "hints_used", 0, 3);
    let duration_ms = reader.integer(&body, "duration_ms").and_then(|value| {
        let converted = i32::try_from(value).ok().filter(|v| *v >= 0);
        if converted.is_none() {
            reader.invalid("duration_ms");
        }
        converted
    });
    reader.finish()?;
    match (
        op_id,
        section_id,
        sentence_id,
        level,
        input,
        score,
        hints_used,
        duration_ms,
    ) {
        (
            Some(op_id),
            Some(section_id),
            Some(sentence_id),
            Some(level),
            Some(input),
            Some(score),
            Some(hints_used),
            Some(duration_ms),
        ) => Ok(Request {
            result: NewResult {
                op_id,
                section_id,
                sentence_id,
                level,
                input,
                total: score.total,
                correct: score.correct,
                missing: score.missing,
                extra: score.extra,
                misspelled: score.misspelled,
                wrong_form: score.wrong_form,
                ratio: score.ratio,
                hints_used,
                duration_ms,
            },
        }),
        _ => Err(ApiError::from(Problem::internal())),
    }
}

pub async fn save_dictation(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    require_key(&headers)?;
    let bytes = read_body(request_body).await?;
    let request = parse(&bytes)?;
    let result = request.result;
    if state.lock.locked(caller.user_id, result.section_id).await {
        return Err(problems::exam_in_progress());
    }
    let transcript = state
        .content
        .section_transcript(caller.user_id, result.section_id, false)
        .await
        .map_err(|error| match error {
            ContentError::NotFound | ContentError::NoTranscript => ApiError::not_found(),
            ContentError::Unavailable => problems::try_again(RETRY_AFTER_SECONDS),
        })?;
    if !transcript
        .sentences
        .iter()
        .any(|sentence| sentence.id == result.sentence_id)
    {
        return Err(ApiError::not_found());
    }
    let saved = save(&state.pool, caller.user_id, &result, state.clock.now())
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "cannot save the dictation result");
            ApiError::from(Problem::internal())
        })?;
    Ok(Reply::json(
        StatusCode::OK,
        json!({"next_level": saved.next_level.as_str(), "change": saved.change.as_str()}),
    )
    .into_response())
}
