//! Error rates (F09-R04, F09-R12), from grouped counts. Pure: no database, no clock. A question
//! that is out (disputed, excluded, removed) is in neither number, because the answer is in
//! doubt. No division by zero anywhere: a rate with nothing answered is `null`.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Date, Duration, OffsetDateTime};

/// Fewer answers than this and the web says "not enough data". To be tuned with F14.
pub const MIN_ANSWERS: i64 = 30;
/// Causes listed one by one; the rest are summed in `other_count`.
pub const TOP_CAUSES: usize = 5;
pub const SKILLS: [&str; 4] = ["listening", "reading", "writing", "speaking"];
pub const NEEDS_CHECK: &str = "NEEDS_CHECK";
pub const OTHER_TYPE: &str = "other";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    Days7,
    Days30,
    Days90,
}

impl Range {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "7d" => Some(Self::Days7),
            "30d" => Some(Self::Days30),
            "90d" => Some(Self::Days90),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Days7 => "7d",
            Self::Days30 => "30d",
            Self::Days90 => "90d",
        }
    }

    pub const fn days(self) -> i64 {
        match self {
            Self::Days7 => 7,
            Self::Days30 => 30,
            Self::Days90 => 90,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeFilter {
    Exam,
    Practice,
    All,
}

impl ModeFilter {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "exam" => Some(Self::Exam),
            "practice" => Some(Self::Practice),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exam => "exam",
            Self::Practice => "practice",
            Self::All => "all",
        }
    }
}

/// `[from, to)` and the period of the same length just before it, `[previous_from, from)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    pub from: OffsetDateTime,
    pub to: OffsetDateTime,
    pub previous_from: OffsetDateTime,
}

impl Period {
    pub fn ending(now: OffsetDateTime, range: Range) -> Self {
        let length = Duration::days(range.days());
        Self {
            from: now - length,
            to: now,
            previous_from: now - length - length,
        }
    }

    pub fn is_current(&self, at: OffsetDateTime) -> bool {
        at >= self.from && at < self.to
    }
}

/// The day of a moment. UTC for now: this service does not know the learner's time zone, and
/// this is the one place to change when it does.
pub fn day_of(at: OffsetDateTime) -> Date {
    at.date()
}

fn day_text(day: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        day.year(),
        u8::from(day.month()),
        day.day()
    )
}

/// Wrong answers per 100 answered, one decimal; `None` when nothing was answered.
pub fn rate_per_100(wrong: i64, answered: i64) -> Option<f64> {
    if answered <= 0 {
        return None;
    }
    let rate = f64::from(i32::try_from(wrong).unwrap_or(i32::MAX)) * 100.0
        / f64::from(i32::try_from(answered).unwrap_or(i32::MAX));
    Some((rate * 10.0).round() / 10.0)
}

/// `count / total` in thousandths; 0 when there is no total.
pub fn share(count: i64, total: i64) -> f64 {
    if total <= 0 {
        return 0.0;
    }
    let value = f64::from(i32::try_from(count).unwrap_or(i32::MAX))
        / f64::from(i32::try_from(total).unwrap_or(i32::MAX));
    (value * 1000.0).round() / 1000.0
}

pub const fn enough_data(answered: i64) -> bool {
    answered >= MIN_ANSWERS
}

/// A count of counted wrong answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrongGroup {
    pub skill: String,
    pub question_type: String,
    /// `NEEDS_CHECK` when the error has no cause yet.
    pub cause: String,
    pub day: Date,
    /// In the period that ends now (else in the one before it).
    pub current: bool,
    pub count: i64,
}

/// A count of right answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RightGroup {
    pub skill: String,
    pub question_type: String,
    pub day: Date,
    /// In the period that ends now (else in the one before it).
    pub current: bool,
    pub count: i64,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Tally {
    answered: i64,
    wrong: i64,
}

impl Tally {
    fn json(self) -> Value {
        json!({
            "answered": self.answered,
            "wrong": self.wrong,
            "rate_per_100": rate_per_100(self.wrong, self.answered),
        })
    }
}

fn text(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

/// The `ErrorStats` body. `wrongs` and `rights` hold groups of both periods; each group says
/// which one it belongs to.
pub fn report(
    range: Range,
    mode: ModeFilter,
    period: Period,
    wrongs: &[WrongGroup],
    rights: &[RightGroup],
) -> Value {
    let mut totals = Tally::default();
    let mut previous = Tally::default();
    let mut skills: BTreeMap<&str, Tally> = SKILLS.iter().map(|s| (*s, Tally::default())).collect();
    let mut types: BTreeMap<String, Tally> = BTreeMap::new();
    let mut causes: BTreeMap<String, i64> = BTreeMap::new();
    let mut days: BTreeMap<Date, Tally> = BTreeMap::new();
    for group in wrongs {
        if group.current {
            totals.wrong += group.count;
            totals.answered += group.count;
            if let Some(tally) = skills.get_mut(group.skill.as_str()) {
                tally.wrong += group.count;
                tally.answered += group.count;
            }
            let tally = types.entry(group.question_type.clone()).or_default();
            tally.wrong += group.count;
            tally.answered += group.count;
            *causes.entry(group.cause.clone()).or_default() += group.count;
            let tally = days.entry(group.day).or_default();
            tally.wrong += group.count;
            tally.answered += group.count;
        } else {
            previous.wrong += group.count;
            previous.answered += group.count;
        }
    }
    for group in rights {
        if group.current {
            totals.answered += group.count;
            if let Some(tally) = skills.get_mut(group.skill.as_str()) {
                tally.answered += group.count;
            }
            types
                .entry(group.question_type.clone())
                .or_default()
                .answered += group.count;
            days.entry(group.day).or_default().answered += group.count;
        } else {
            previous.answered += group.count;
        }
    }
    let by_skill: Vec<Value> = SKILLS
        .iter()
        .map(|skill| {
            let tally = skills.get(skill).copied().unwrap_or_default();
            json!({
                "skill": skill,
                "answered": tally.answered,
                "wrong": tally.wrong,
                "rate_per_100": rate_per_100(tally.wrong, tally.answered),
            })
        })
        .collect();
    let mut typed: Vec<(String, Tally)> = types
        .into_iter()
        .filter(|(_, tally)| tally.answered > 0)
        .collect();
    typed.sort_by(|a, b| {
        b.1.wrong
            .cmp(&a.1.wrong)
            .then(b.1.answered.cmp(&a.1.answered))
            .then(a.0.cmp(&b.0))
    });
    let by_question_type: Vec<Value> = typed
        .into_iter()
        .map(|(slug, tally)| {
            json!({
                "question_type": slug,
                "answered": tally.answered,
                "wrong": tally.wrong,
                "rate_per_100": rate_per_100(tally.wrong, tally.answered),
            })
        })
        .collect();
    let (by_cause, other_count) = top_causes(causes, totals.wrong);
    let timeline: Vec<Value> = days
        .into_iter()
        .filter(|(_, tally)| tally.answered > 0)
        .map(|(day, tally)| {
            json!({"date": day_text(day), "answered": tally.answered, "wrong": tally.wrong})
        })
        .collect();
    json!({
        "range": range.as_str(),
        "mode": mode.as_str(),
        "from": text(period.from),
        "to": text(period.to),
        "enough_data": enough_data(totals.answered),
        "min_answers": MIN_ANSWERS,
        "totals": totals.json(),
        "previous": if previous.answered == 0 { Value::Null } else { previous.json() },
        "by_skill": by_skill,
        "by_cause": by_cause,
        "other_count": other_count,
        "by_question_type": by_question_type,
        "timeline": timeline,
    })
}

/// The top causes by count (ties by code) with their share of `total`, and the count of the rest.
pub fn top_causes(causes: BTreeMap<String, i64>, total: i64) -> (Vec<Value>, i64) {
    let mut list: Vec<(String, i64)> = causes.into_iter().filter(|(_, count)| *count > 0).collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let other: i64 = list.iter().skip(TOP_CAUSES).map(|(_, count)| count).sum();
    let top = list
        .into_iter()
        .take(TOP_CAUSES)
        .map(|(cause, count)| json!({"cause": cause, "count": count, "share": share(count, total)}))
        .collect();
    (top, other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t2_09_rates_never_divide_by_zero_and_have_one_decimal() {
        let cases = [
            (0, 0, None),
            (5, 0, None),
            (0, 10, Some(0.0)),
            (1, 3, Some(33.3)),
            (2, 3, Some(66.7)),
            (30, 120, Some(25.0)),
            (7, 7, Some(100.0)),
        ];
        for (wrong, answered, want) in cases {
            assert_eq!(rate_per_100(wrong, answered), want, "{wrong}/{answered}");
        }
    }

    #[test]
    fn t2_09_share_is_zero_without_a_total() {
        assert_eq!(share(0, 0), 0.0);
        assert_eq!(share(3, 0), 0.0);
        assert_eq!(share(12, 30), 0.4);
        assert_eq!(share(1, 3), 0.333);
    }

    #[test]
    fn t2_09_enough_data_starts_at_thirty() {
        assert!(!enough_data(0));
        assert!(!enough_data(29));
        assert!(enough_data(30));
        assert!(enough_data(31));
    }

    #[test]
    fn f09_r12_the_top_five_causes_and_the_rest() {
        let counts: BTreeMap<String, i64> = [
            ("C", 5),
            ("A", 5),
            ("B", 9),
            ("D", 4),
            ("E", 3),
            ("F", 2),
            ("G", 1),
            ("Z", 0),
        ]
        .into_iter()
        .map(|(cause, count)| (cause.to_owned(), count))
        .collect();
        let (top, other) = top_causes(counts, 29);
        let names: Vec<&str> = top.iter().filter_map(|row| row["cause"].as_str()).collect();
        assert_eq!(names, ["B", "A", "C", "D", "E"]);
        assert_eq!(other, 3);
        let shown: i64 = top.iter().filter_map(|row| row["count"].as_i64()).sum();
        assert_eq!(shown + other, 29);
    }

    #[test]
    fn f09_r04_the_period_includes_from_and_leaves_out_to() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(400);
        let period = Period::ending(now, Range::Days7);
        assert!(period.is_current(period.from));
        assert!(!period.is_current(period.to));
        assert!(!period.is_current(period.from - Duration::seconds(1)));
        assert_eq!(period.previous_from, now - Duration::days(14));
    }

    #[test]
    fn f09_r04_empty_input_gives_zeros_and_no_previous() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(400);
        let body = report(
            Range::Days30,
            ModeFilter::All,
            Period::ending(now, Range::Days30),
            &[],
            &[],
        );
        assert_eq!(body["enough_data"], false);
        assert_eq!(body["totals"]["rate_per_100"], Value::Null);
        assert_eq!(body["previous"], Value::Null);
        assert_eq!(body["by_skill"].as_array().map(Vec::len), Some(4));
        assert_eq!(body["by_skill"][0]["skill"], "listening");
        assert_eq!(body["by_cause"], json!([]));
        assert_eq!(body["other_count"], 0);
        assert_eq!(body["timeline"], json!([]));
    }
}
