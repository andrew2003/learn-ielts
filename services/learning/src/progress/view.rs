//! The parts of the progress answers, built from the kept attempts. Pure.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Date, Duration, OffsetDateTime};

use super::band::{self, Attempt, Estimate, Point};
use crate::store::attempt_progress::Row;

pub const MAX_POINTS: usize = 200;
pub const MAX_MARKERS: usize = 50;
const BELOW_TABLE: &str = "BELOW_4";

pub fn timestamp(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

pub fn attempts_of(rows: &[Row]) -> Vec<Attempt> {
    rows.iter()
        .map(|row| Attempt {
            attempt_id: row.attempt_id,
            section_id: row.section_id,
            submitted_at: row.submitted_at,
            exam: row.mode == "exam",
            band: row.band,
            below_table: row.band_note.as_deref() == Some(BELOW_TABLE),
            band_table_version: row.band_table_version,
            flags: row.flags.clone(),
            source_kind: row.source_kind.clone(),
            trust: row.trust.clone(),
        })
        .collect()
}

/// `SkillBand`. A skill that cannot be studied yet has no estimate.
pub fn skill_band(skill: &str, estimate: Option<&Estimate>) -> Value {
    let range = estimate.and_then(|found| found.range);
    json!({
        "skill": skill,
        "available": estimate.is_some(),
        "band": range.map(|range| json!({"low": range.low, "high": range.high})),
        "basis": estimate.map_or(band::Basis::None, |found| found.basis).as_str(),
        "valid_exams": estimate.map_or(0, |found| found.valid_exams),
        "need_more": estimate.map_or(band::NEEDED, Estimate::need_more),
    })
}

fn point_json(point: &Point) -> Value {
    let range = point.range();
    json!({
        "at": timestamp(point.at),
        "attempt_id": point.attempt_id,
        "low": range.map(|range| range.low),
        "high": range.map(|range| range.high),
        "counted": point.counted,
        "excluded": point.excluded.map(band::Excluded::as_str),
    })
}

/// The newest [`MAX_POINTS`] points of one line, oldest first.
pub fn line(points: &[Point], since: Option<OffsetDateTime>, ai_made: bool) -> Vec<Value> {
    let shown: Vec<&Point> = points
        .iter()
        .filter(|point| point.ai_made == ai_made && since.is_none_or(|since| point.at >= since))
        .collect();
    shown
        .iter()
        .skip(shown.len().saturating_sub(MAX_POINTS))
        .map(|point| point_json(point))
        .collect()
}

/// The exams that were graded with another band table than the exam before.
pub fn table_changes(points: &[Point]) -> Vec<OffsetDateTime> {
    let mut last = None;
    let mut found = Vec::new();
    for point in points {
        let Some(version) = point.band_table_version else {
            continue;
        };
        if last.is_some_and(|previous| previous != version) {
            found.push(point.at);
        }
        last = Some(version);
    }
    found
}

/// The newest [`MAX_MARKERS`] markers of both kinds, oldest first.
pub fn markers(tables: &[OffsetDateTime], models: &[OffsetDateTime]) -> Vec<Value> {
    let mut found: Vec<(OffsetDateTime, &str)> = tables
        .iter()
        .map(|at| (*at, "band_table_changed"))
        .chain(models.iter().map(|at| (*at, "model_changed")))
        .collect();
    found.sort_unstable();
    found
        .iter()
        .skip(found.len().saturating_sub(MAX_MARKERS))
        .map(|(at, kind)| json!({"at": timestamp(*at), "kind": kind}))
        .collect()
}

/// Right answers per question type and per topic of these attempts.
pub fn accuracy<'a>(rows: impl Iterator<Item = &'a Row>) -> (Vec<Value>, Vec<Value>) {
    let mut types: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    let mut topics: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    for row in rows {
        for found in &row.by_type.0 {
            let total = types.entry(&found.kind).or_default();
            total.0 += found.answered;
            total.1 += found.correct;
        }
        for found in &row.by_topic.0 {
            let total = topics.entry(&found.topic).or_default();
            total.0 += found.answered;
            total.1 += found.correct;
        }
    }
    (
        types
            .into_iter()
            .map(|(name, (answered, correct))| {
                json!({"question_type": name, "answered": answered, "correct": correct})
            })
            .collect(),
        topics
            .into_iter()
            .map(|(name, (answered, correct))| {
                json!({"topic": name, "answered": answered, "correct": correct})
            })
            .collect(),
    )
}

/// The last two exams side by side; `None` while there are fewer. `rows` are oldest first.
pub fn compare(rows: &[Row]) -> Option<Value> {
    let score = |row: &Row| {
        json!({
            "attempt_id": row.attempt_id,
            "at": timestamp(row.submitted_at),
            "correct": row.raw,
            "total": row.max,
        })
    };
    let mut exams = rows.iter().rev().filter(|row| row.mode == "exam");
    let latest = exams.next()?;
    let previous = exams.next()?;
    Some(json!({"latest": score(latest), "previous": score(previous)}))
}

/// The seven days from Monday that hold `today`.
pub fn week_of(today: Date) -> [Date; 7] {
    let monday = today - Duration::days(i64::from(today.weekday().number_days_from_monday()));
    std::array::from_fn(|day| {
        monday.saturating_add(Duration::days(i64::try_from(day).unwrap_or_default()))
    })
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;

    #[test]
    fn f12_r07_a_week_starts_on_monday() {
        let week = week_of(date!(2027 - 04 - 01));
        assert_eq!(week[0], date!(2027 - 03 - 29));
        assert_eq!(week[6], date!(2027 - 04 - 04));
        assert_eq!(week_of(date!(2027 - 03 - 29)), week);
        assert_eq!(week_of(date!(2027 - 04 - 04)), week);
    }
}
