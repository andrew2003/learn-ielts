//! The band estimate of one skill from the graded attempts of one learner (F12-R01). Pure: the
//! attempts, the time and the band the learner gave themselves go in.

use std::collections::HashSet;

use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Only exams of the last sixty days are averaged.
const WINDOW: Duration = Duration::days(60);
/// Weights in tenths, newest exam first: by how many exams are used.
const WEIGHTS: [&[i32]; 3] = [&[10], &[6, 4], &[5, 3, 2]];
/// Fewer valid exams than this and the estimate is provisional.
pub const NEEDED: usize = 2;
/// Bands are counted in half bands. A score below the lowest row of the table counts as 3.5:
/// leaving it out would flatter the estimate.
const BELOW_TABLE_HALVES: i32 = 7;
const MAX_HALVES: i32 = 18;

/// One graded attempt, as the projection keeps it.
#[derive(Debug, Clone)]
pub struct Attempt {
    pub attempt_id: Uuid,
    pub section_id: Uuid,
    pub submitted_at: OffsetDateTime,
    pub exam: bool,
    pub band: Option<f64>,
    /// No band because the score is below the lowest row of the table.
    pub below_table: bool,
    pub band_table_version: Option<i32>,
    pub flags: Vec<String>,
    pub source_kind: Option<String>,
    pub trust: Option<String>,
}

/// Why an exam does not count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Excluded {
    Retake,
    Incomplete,
    Interrupted,
    AiAnswersUnchecked,
    Unverified,
}

impl Excluded {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Retake => "retake",
            Self::Incomplete => "incomplete",
            Self::Interrupted => "interrupted",
            Self::AiAnswersUnchecked => "ai_answers_unchecked",
            Self::Unverified => "unverified",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub low: f64,
    pub high: f64,
}

/// One exam on the line of the skill. Tests made by AI have a line of their own.
#[derive(Debug, Clone)]
pub struct Point {
    pub attempt_id: Uuid,
    pub at: OffsetDateTime,
    halves: Option<i32>,
    pub excluded: Option<Excluded>,
    pub ai_made: bool,
    /// Whether [`estimate`] averages this exam.
    pub counted: bool,
    pub band_table_version: Option<i32>,
}

impl Point {
    /// The band of this one exam as a range.
    pub fn range(&self) -> Option<Range> {
        self.halves.map(|halves| around(halves, 1))
    }

    /// Whether the exam may be part of the estimate while it is recent enough.
    fn is_valid(&self) -> bool {
        !self.ai_made && self.excluded.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    None,
    Provisional,
    Estimate,
}

impl Basis {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Provisional => "provisional",
            Self::Estimate => "estimate",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimate {
    pub range: Option<Range>,
    pub basis: Basis,
    pub valid_exams: usize,
}

impl Estimate {
    pub fn need_more(&self) -> usize {
        NEEDED.saturating_sub(self.valid_exams)
    }
}

/// `halves` half bands give or take `spread` half bands, inside the scale.
fn around(halves: i32, spread: i32) -> Range {
    let band = |value: i32| f64::from(value.clamp(0, MAX_HALVES)) / 2.0;
    Range {
        low: band(halves - spread),
        high: band(halves + spread),
    }
}

/// Every exam attempt as a point, oldest first. `attempts` holds the practice attempts too: they
/// are no point, but a later exam on the same section is a retake. The newest valid exams of the
/// window that ends at `now` are the counted ones.
pub fn points(attempts: &[Attempt], now: OffsetDateTime) -> Vec<Point> {
    let mut ordered: Vec<&Attempt> = attempts.iter().collect();
    ordered.sort_by_key(|attempt| (attempt.submitted_at, attempt.attempt_id));
    let mut seen: HashSet<Uuid> = HashSet::new();
    let mut found = Vec::new();
    for attempt in ordered {
        let again = !seen.insert(attempt.section_id);
        if !attempt.exam {
            continue;
        }
        let halves = match attempt.band {
            Some(band) => Some(halves_of(band)),
            None => attempt.below_table.then_some(BELOW_TABLE_HALVES),
        };
        found.push(Point {
            attempt_id: attempt.attempt_id,
            at: attempt.submitted_at,
            halves,
            excluded: excluded(attempt, again, halves),
            ai_made: attempt.source_kind.as_deref() == Some("ai_made"),
            counted: false,
            band_table_version: attempt.band_table_version,
        });
    }
    found
        .iter_mut()
        .rev()
        .filter(|point| point.is_valid() && point.at >= now - WINDOW)
        .take(WEIGHTS.len())
        .for_each(|point| point.counted = true);
    found
}

/// The first reason that applies.
fn excluded(attempt: &Attempt, again: bool, halves: Option<i32>) -> Option<Excluded> {
    let has = |flag: &str| attempt.flags.iter().any(|found| found == flag);
    if again || has("RETAKE") {
        return Some(Excluded::Retake);
    }
    if halves.is_none() || has("INCOMPLETE_TEST") || has("GROUP_SELECTION") {
        return Some(Excluded::Incomplete);
    }
    if has("INTERRUPTED") || has("INTERRUPT_LIMIT_EXCEEDED") {
        return Some(Excluded::Interrupted);
    }
    if has("AI_ANSWER_KEY") {
        return Some(Excluded::AiAnswersUnchecked);
    }
    // The learner's own uploads and the tests made by AI are unverified by nature; a test with
    // no known source is taken as an upload.
    let collected = attempt
        .source_kind
        .as_deref()
        .is_some_and(|kind| kind != "user_upload" && kind != "ai_made");
    (collected && attempt.trust.as_deref() == Some("unverified")).then_some(Excluded::Unverified)
}

/// The nearest half band, counted in half bands; a quarter goes up.
fn halves_of(band: f64) -> i32 {
    (1..=MAX_HALVES)
        .take_while(|halves| f64::from(*halves) - 0.5 <= band * 2.0)
        .last()
        .unwrap_or(0)
}

/// The estimate from the counted points of [`points`]. `self_band` is used only while the
/// learner never had a valid exam.
pub fn estimate(points: &[Point], self_band: Option<f64>) -> Estimate {
    let newest: Vec<i32> = points
        .iter()
        .rev()
        .filter(|point| point.counted)
        .filter_map(|point| point.halves)
        .collect();
    let Some(weights) = newest.len().checked_sub(1).and_then(|at| WEIGHTS.get(at)) else {
        return match self_band.filter(|_| !points.iter().any(Point::is_valid)) {
            Some(band) => Estimate {
                range: Some(around(halves_of(band), 2)),
                basis: Basis::Provisional,
                valid_exams: 0,
            },
            None => Estimate {
                range: None,
                basis: Basis::None,
                valid_exams: 0,
            },
        };
    };
    // Tenths of a half band; adding half of ten before dividing sends a quarter band up.
    let sum: i32 = newest
        .iter()
        .zip(*weights)
        .map(|(halves, weight)| halves * weight)
        .sum();
    let (basis, spread) = if newest.len() < NEEDED {
        (Basis::Provisional, 2)
    } else {
        (Basis::Estimate, 1)
    };
    Estimate {
        range: Some(around((sum + 5) / 10, spread)),
        basis,
        valid_exams: newest.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
    }

    /// An exam of its own section, `days` days ago.
    fn exam(days: i64, band: f64) -> Attempt {
        Attempt {
            attempt_id: Uuid::now_v7(),
            section_id: Uuid::now_v7(),
            submitted_at: now() - Duration::days(days),
            exam: true,
            band: Some(band),
            below_table: false,
            band_table_version: Some(1),
            flags: Vec::new(),
            source_kind: Some("official".to_owned()),
            trust: Some("official".to_owned()),
        }
    }

    fn flagged(flag: &str) -> Attempt {
        Attempt {
            flags: vec![flag.to_owned()],
            ..exam(1, 6.0)
        }
    }

    fn from(source_kind: Option<&str>, trust: Option<&str>) -> Attempt {
        Attempt {
            source_kind: source_kind.map(str::to_owned),
            trust: trust.map(str::to_owned),
            ..exam(1, 6.0)
        }
    }

    /// `(range, basis, exams used)`.
    type Read = (Option<(f64, f64)>, &'static str, usize);

    fn read(attempts: &[Attempt], self_band: Option<f64>) -> Read {
        let found = estimate(&points(attempts, now()), self_band);
        (
            found.range.map(|range| (range.low, range.high)),
            found.basis.as_str(),
            found.valid_exams,
        )
    }

    #[test]
    fn f12_r01_band_table_of_cases() {
        let none = (None, "none", 0);
        let below = Attempt {
            band: None,
            below_table: true,
            ..exam(1, 0.0)
        };
        let cases: Vec<(&str, Vec<Attempt>, Read)> = vec![
            ("no exam", vec![], none),
            (
                "one",
                vec![exam(1, 6.0)],
                (Some((5.0, 7.0)), "provisional", 1),
            ),
            (
                "two: 6.3 is nearer 6.5",
                vec![exam(9, 6.0), exam(1, 6.5)],
                (Some((6.0, 7.0)), "estimate", 2),
            ),
            (
                "two: 6.2 is nearer 6.0",
                vec![exam(9, 6.5), exam(1, 6.0)],
                (Some((5.5, 6.5)), "estimate", 2),
            ),
            (
                "three: 6.25 goes up",
                vec![exam(9, 6.0), exam(5, 6.0), exam(1, 6.5)],
                (Some((6.0, 7.0)), "estimate", 3),
            ),
            (
                "three: 6.75 goes up",
                vec![exam(9, 6.5), exam(5, 6.5), exam(1, 7.0)],
                (Some((6.5, 7.5)), "estimate", 3),
            ),
            (
                "the fourth newest is left out",
                vec![exam(20, 2.0), exam(9, 6.0), exam(5, 6.0), exam(1, 6.0)],
                (Some((5.5, 6.5)), "estimate", 3),
            ),
            (
                "sixty days old still counts",
                vec![exam(60, 6.0)],
                (Some((5.0, 7.0)), "provisional", 1),
            ),
            ("61 days old does not", vec![exam(61, 6.0)], none),
            (
                "below the table is 3.5",
                vec![below],
                (Some((2.5, 4.5)), "provisional", 1),
            ),
            (
                "the scale ends at 9",
                vec![exam(1, 9.0)],
                (Some((8.0, 9.0)), "provisional", 1),
            ),
            (
                "a test made by AI is apart",
                vec![from(Some("ai_made"), Some("unverified"))],
                none,
            ),
            (
                "practice is no point",
                vec![Attempt {
                    exam: false,
                    ..exam(1, 6.0)
                }],
                none,
            ),
        ];
        for (name, attempts, expected) in cases {
            assert_eq!(read(&attempts, None), expected, "{name}");
        }
    }

    #[test]
    fn f12_r01_every_reason_to_leave_an_exam_out() {
        let no_band = Attempt {
            band: None,
            ..exam(1, 0.0)
        };
        let retake_and_interrupted = Attempt {
            flags: vec!["INTERRUPTED".to_owned(), "RETAKE".to_owned()],
            ..exam(1, 6.0)
        };
        let cases = [
            (flagged("RETAKE"), Some(Excluded::Retake)),
            (retake_and_interrupted, Some(Excluded::Retake)),
            (no_band, Some(Excluded::Incomplete)),
            (flagged("INCOMPLETE_TEST"), Some(Excluded::Incomplete)),
            (flagged("GROUP_SELECTION"), Some(Excluded::Incomplete)),
            (flagged("INTERRUPTED"), Some(Excluded::Interrupted)),
            (
                flagged("INTERRUPT_LIMIT_EXCEEDED"),
                Some(Excluded::Interrupted),
            ),
            (flagged("AI_ANSWER_KEY"), Some(Excluded::AiAnswersUnchecked)),
            (
                from(Some("official"), Some("unverified")),
                Some(Excluded::Unverified),
            ),
            (
                from(Some("practice"), Some("unverified")),
                Some(Excluded::Unverified),
            ),
            (from(Some("user_upload"), Some("unverified")), None),
            (from(Some("official"), Some("recalled")), None),
            (from(None, Some("unverified")), None),
            (from(None, None), None),
            (flagged("TIMED_OUT"), None),
        ];
        for (attempt, expected) in cases {
            let found = points(std::slice::from_ref(&attempt), now());
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].excluded, expected, "{attempt:?}");
            assert_eq!(found[0].counted, expected.is_none(), "{attempt:?}");
            let counted = usize::from(expected.is_none());
            assert_eq!(read(&[attempt], None).2, counted);
        }
    }

    #[test]
    fn f12_r01_counted_are_the_three_newest_valid_exams_of_the_window() {
        let attempts = [
            exam(1, 6.0),
            flagged("INTERRUPTED"),
            exam(2, 6.0),
            from(Some("ai_made"), None),
            exam(61, 6.0),
            exam(3, 6.0),
            exam(4, 6.0),
        ];
        let found = points(&attempts, now());
        let counted: Vec<i64> = found
            .iter()
            .filter(|point| point.counted)
            .map(|point| (now() - point.at).whole_days())
            .collect();
        assert_eq!(counted, [3, 2, 1]);
        assert_eq!(estimate(&found, None).valid_exams, counted.len());
        assert_eq!(found[0].excluded, None, "too old is no exclusion");
        assert!(!points(&[exam(61, 6.0)], now())[0].counted);
    }

    #[test]
    fn f12_r01_an_earlier_attempt_of_the_section_makes_a_retake() {
        let section = Uuid::now_v7();
        let on_section = |days: i64, mode_is_exam: bool| Attempt {
            section_id: section,
            exam: mode_is_exam,
            ..exam(days, 6.0)
        };
        let after_practice = points(&[on_section(1, true), on_section(3, false)], now());
        assert_eq!(after_practice.len(), 1);
        assert_eq!(after_practice[0].excluded, Some(Excluded::Retake));

        let two_exams = points(&[on_section(1, true), on_section(3, true)], now());
        let reasons: Vec<_> = two_exams.iter().map(|point| point.excluded).collect();
        assert_eq!(reasons, [None, Some(Excluded::Retake)], "oldest first");
    }

    #[test]
    fn f10_r04_the_band_the_learner_gave_until_an_exam_counts() {
        let given = (Some((4.5, 6.5)), "provisional", 0);
        assert_eq!(read(&[], Some(5.5)), given);
        assert_eq!(read(&[flagged("INTERRUPTED")], Some(5.5)), given);
        assert_eq!(
            read(&[exam(1, 7.0)], Some(5.5)),
            (Some((6.0, 8.0)), "provisional", 1)
        );
        assert_eq!(read(&[exam(90, 7.0)], Some(5.5)), (None, "none", 0));
    }

    #[test]
    fn f12_r01_need_more_and_the_range_of_one_point() {
        let found = estimate(&points(&[exam(1, 6.0)], now()), None);
        assert_eq!(found.need_more(), 1);
        assert_eq!(estimate(&[], None).need_more(), 2);
        let point = &points(&[exam(1, 6.0)], now())[0];
        assert_eq!(
            point.range(),
            Some(Range {
                low: 5.5,
                high: 6.5
            })
        );
    }
}
