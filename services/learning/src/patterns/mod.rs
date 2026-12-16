//! Error patterns: the rules that order them and move them along (F09-R02, F09-R03, F09-R07).
//! Pure: no database, no clock. The store fetches the facts, the API shows the result.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

/// Counted errors of this many days are in the score.
pub const WINDOW_DAYS: i64 = 14;
/// "This week" in the list.
pub const WEEK_DAYS: i64 = 7;
/// Right answers that move `fixing` to `stable`.
pub const STABLE_AFTER: usize = 2;
/// Right answers, on this many different days, that make the web offer "fixed".
pub const SUGGEST_AFTER: usize = 3;
/// Errors counted in the score at most.
const COUNT_CAP: i64 = 10;
/// A type with at least this many questions in the attempt weighs most.
const BIG_TYPE_QUESTIONS: i32 = 8;
const RECENT_DAYS: i64 = 2;
const REPEATED_FROM: i64 = 3;

/// What the store knows about one pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub id: Uuid,
    pub skill: String,
    pub code: String,
    pub cause: String,
    pub status: String,
    pub first_seen_at: OffsetDateTime,
    pub last_seen_at: OffsetDateTime,
    pub fixed_at: Option<OffsetDateTime>,
    /// Counted errors in the last 7 and 14 days.
    pub count_7d: i64,
    pub count_14d: i64,
    pub last_counted_at: Option<OffsetDateTime>,
    pub max_type_questions: Option<i32>,
    /// Instances that a regrade has not removed.
    pub live: i64,
    /// When the qualifying right answers happened (see the store).
    pub right_times: Vec<OffsetDateTime>,
}

/// The weight of the question type: big sections count most, spelling and carelessness least.
pub fn impact(max_type_questions: Option<i32>, cause: &str) -> f64 {
    if max_type_questions.is_some_and(|count| count >= BIG_TYPE_QUESTIONS) {
        3.0
    } else if matches!(cause, "SPELLING" | "CARELESS") {
        1.0
    } else {
        2.0
    }
}

/// An opaque whole number: higher comes first. Zero when no counted error is in the window.
pub fn priority(facts: &Facts, now: OffsetDateTime, weakest: bool) -> i64 {
    let Some(last) = facts.last_counted_at else {
        return 0;
    };
    if facts.count_14d == 0 {
        return 0;
    }
    let days = ((now - last).as_seconds_f64() / 86_400.0).max(0.0);
    let mut score = facts.count_14d.min(COUNT_CAP) as f64
        * impact(facts.max_type_questions, &facts.cause)
        * 0.5_f64.powf(days / 7.0);
    if weakest {
        score *= 1.3;
    }
    if facts.status == "relapsed" {
        score *= 1.5;
    }
    (score * 1000.0).round() as i64
}

/// The skill with the lowest mean band, when at least two skills have one and one is lowest.
pub fn weakest_skill(means: &[(String, f64)]) -> Option<&str> {
    if means.len() < 2 {
        return None;
    }
    let lowest = means
        .iter()
        .min_by(|left, right| left.1.total_cmp(&right.1))?;
    let tied = means
        .iter()
        .filter(|other| (other.1 - lowest.1).abs() < 1e-9)
        .count();
    (tied == 1).then_some(lowest.0.as_str())
}

pub fn reasons(facts: &Facts, now: OffsetDateTime, weakest: bool) -> Vec<&'static str> {
    let mut out = Vec::new();
    if facts.count_14d >= REPEATED_FROM {
        out.push("REPEATED");
    }
    if facts.status == "relapsed" {
        out.push("RELAPSED");
    }
    if weakest {
        out.push("WEAKEST_SKILL");
    }
    if facts
        .last_counted_at
        .is_some_and(|last| now - last <= time::Duration::days(RECENT_DAYS))
    {
        out.push("RECENT");
    }
    out
}

fn distinct_days(times: &[OffsetDateTime]) -> usize {
    let mut days: Vec<_> = times.iter().map(|time| time.date()).collect();
    days.sort_unstable();
    days.dedup();
    days.len()
}

/// Only a hint for the web: three right answers on three days of a pattern that is being fixed.
pub fn suggest_fixed(status: &str, right_times: &[OffsetDateTime]) -> bool {
    matches!(status, "fixing" | "stable")
        && right_times.len() >= SUGGEST_AFTER
        && distinct_days(right_times) >= SUGGEST_AFTER
}

/// Whether a `fixing` pattern with this many qualifying right answers becomes `stable`. Nothing
/// goes further: only the learner marks a pattern fixed.
pub fn becomes_stable(status: &str, qualifying: usize) -> bool {
    status == "fixing" && qualifying >= STABLE_AFTER
}

/// A pattern ready to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Scored {
    pub facts: Facts,
    pub priority: i64,
    pub reasons: Vec<&'static str>,
    pub suggest_fixed: bool,
}

pub fn score(facts: Facts, now: OffsetDateTime, weakest: Option<&str>) -> Scored {
    let is_weakest = weakest == Some(facts.skill.as_str());
    Scored {
        priority: priority(&facts, now, is_weakest),
        reasons: reasons(&facts, now, is_weakest),
        suggest_fixed: suggest_fixed(&facts.status, &facts.right_times),
        facts,
    }
}

fn millis(time: OffsetDateTime) -> i64 {
    i64::try_from(time.unix_timestamp_nanos() / 1_000_000).unwrap_or(0)
}

pub fn summary_json(scored: &Scored) -> Value {
    let facts = &scored.facts;
    json!({
        "id": facts.id,
        "skill": facts.skill,
        "code": facts.code,
        "cause": facts.cause,
        "count_7d": facts.count_7d,
        "priority": scored.priority,
        "reasons": scored.reasons,
        "status": facts.status,
        "suggest_fixed": scored.suggest_fixed,
        "last_seen_at": facts.last_seen_at.format(&Rfc3339).unwrap_or_default(),
    })
}

/// Which list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    ToFix,
    All,
    Fixed,
}

impl Tab {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "to_fix" => Some(Self::ToFix),
            "all" => Some(Self::All),
            "fixed" => Some(Self::Fixed),
            _ => None,
        }
    }

    pub fn default_limit(self) -> usize {
        match self {
            Self::ToFix => 3,
            Self::All | Self::Fixed => 20,
        }
    }

    fn includes(self, scored: &Scored) -> bool {
        let facts = &scored.facts;
        match self {
            Self::ToFix => {
                matches!(
                    facts.status.as_str(),
                    "new" | "fixing" | "stable" | "relapsed"
                ) && facts.count_14d >= 1
            }
            Self::All => facts.live >= 1,
            Self::Fixed => facts.status == "fixed",
        }
    }
}

/// Where a list stands: the two numbers it is sorted by, then the id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub first: i64,
    pub second: i64,
    pub id: Uuid,
}

impl Position {
    pub fn of(tab: Tab, scored: &Scored) -> Self {
        let facts = &scored.facts;
        let first = match tab {
            Tab::Fixed => facts.fixed_at.map_or(0, millis),
            Tab::ToFix | Tab::All => scored.priority,
        };
        Self {
            first,
            second: millis(facts.last_seen_at),
            id: facts.id,
        }
    }

    /// Greater means later in the list: higher numbers come first, then the lower id.
    fn rank(self) -> (std::cmp::Reverse<i64>, std::cmp::Reverse<i64>, Uuid) {
        (
            std::cmp::Reverse(self.first),
            std::cmp::Reverse(self.second),
            self.id,
        )
    }

    pub fn encode(self) -> String {
        URL_SAFE_NO_PAD.encode(format!("{}:{}:{}", self.first, self.second, self.id))
    }

    pub fn decode(text: &str) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
        let text = String::from_utf8(bytes).ok()?;
        let mut parts = text.split(':');
        let first = parts.next()?.parse().ok()?;
        let second = parts.next()?.parse().ok()?;
        let id = Uuid::parse_str(parts.next()?).ok()?;
        parts.next().is_none().then_some(Self { first, second, id })
    }
}

/// Where a page of the errors of one pattern stops: the last row's time (to the microsecond, as
/// the database keeps it) and id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceCursor {
    pub at: OffsetDateTime,
    pub id: Uuid,
}

impl InstanceCursor {
    pub fn encode(self) -> String {
        let micros = self.at.unix_timestamp_nanos() / 1000;
        URL_SAFE_NO_PAD.encode(format!("{micros}:{}", self.id))
    }

    pub fn decode(text: &str) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
        let text = String::from_utf8(bytes).ok()?;
        let (micros, id) = text.split_once(':')?;
        let micros: i128 = micros.parse().ok()?;
        let at = OffsetDateTime::from_unix_timestamp_nanos(micros.checked_mul(1000)?).ok()?;
        Some(Self {
            at,
            id: Uuid::parse_str(id).ok()?,
        })
    }
}

/// One page of a list.
#[derive(Debug, PartialEq)]
pub struct Page {
    pub items: Vec<Scored>,
    pub next: Option<Position>,
}

/// The patterns of the tab, in order, after `after`, at most `limit`.
pub fn page(
    tab: Tab,
    skill: Option<&str>,
    all: Vec<Scored>,
    after: Option<Position>,
    limit: usize,
) -> Page {
    let mut listed: Vec<(Position, Scored)> = all
        .into_iter()
        .filter(|scored| tab.includes(scored))
        .filter(|scored| skill.is_none_or(|skill| scored.facts.skill == skill))
        .map(|scored| (Position::of(tab, &scored), scored))
        .collect();
    listed.sort_by_key(|(position, _)| position.rank());
    let mut rest = listed
        .into_iter()
        .filter(|(position, _)| after.is_none_or(|after| position.rank() > after.rank()))
        .collect::<Vec<_>>();
    let more = rest.len() > limit;
    rest.truncate(limit);
    let next = if more {
        rest.last().map(|(position, _)| *position)
    } else {
        None
    };
    Page {
        items: rest.into_iter().map(|(_, scored)| scored).collect(),
        next,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH + time::Duration::days(20_000)
    }

    fn facts(count: i64, days_ago: i64) -> Facts {
        Facts {
            id: Uuid::from_u128(1),
            skill: "listening".to_owned(),
            code: "FORM_COMPLETION".to_owned(),
            cause: "NOT_HEARD".to_owned(),
            status: "new".to_owned(),
            first_seen_at: now() - time::Duration::days(days_ago),
            last_seen_at: now() - time::Duration::days(days_ago),
            fixed_at: None,
            count_7d: count,
            count_14d: count,
            last_counted_at: Some(now() - time::Duration::days(days_ago)),
            max_type_questions: Some(4),
            live: count,
            right_times: Vec::new(),
        }
    }

    #[test]
    fn f09_r02_priority_table() {
        let cases: [(i64, i64, i64); 7] = [
            (1, 0, 2000),
            (3, 0, 6000),
            (10, 0, 20_000),
            (12, 0, 20_000),
            (3, 7, 3000),
            (3, 14, 1500),
            (0, 0, 0),
        ];
        for (count, days, expected) in cases {
            assert_eq!(
                priority(&facts(count, days), now(), false),
                expected,
                "count {count}, days {days}"
            );
        }
    }

    #[test]
    fn f09_r02_impact_follows_the_type_size_then_the_cause() {
        let mut big = facts(1, 0);
        big.max_type_questions = Some(8);
        assert_eq!(priority(&big, now(), false), 3000);
        big.cause = "SPELLING".to_owned();
        assert_eq!(priority(&big, now(), false), 3000);
        let mut spelling = facts(1, 0);
        spelling.cause = "SPELLING".to_owned();
        assert_eq!(priority(&spelling, now(), false), 1000);
        spelling.cause = "CARELESS".to_owned();
        assert_eq!(priority(&spelling, now(), false), 1000);
    }

    #[test]
    fn f09_r02_relapsed_and_weakest_skill_raise_the_score() {
        let mut relapsed = facts(1, 0);
        relapsed.status = "relapsed".to_owned();
        assert_eq!(priority(&relapsed, now(), false), 3000);
        assert_eq!(priority(&facts(1, 0), now(), true), 2600);
        assert_eq!(priority(&relapsed, now(), true), 3900);
    }

    #[test]
    fn f09_r02_weakest_skill_needs_two_skills_and_a_clear_lowest() {
        let one = vec![("listening".to_owned(), 5.0)];
        assert_eq!(weakest_skill(&one), None);
        let two = vec![("listening".to_owned(), 6.5), ("reading".to_owned(), 5.5)];
        assert_eq!(weakest_skill(&two), Some("reading"));
        let tied = vec![("listening".to_owned(), 6.0), ("reading".to_owned(), 6.0)];
        assert_eq!(weakest_skill(&tied), None);
        assert_eq!(weakest_skill(&[]), None);
    }

    #[test]
    fn f09_r02_reasons() {
        let mut row = facts(3, 0);
        row.status = "relapsed".to_owned();
        assert_eq!(
            reasons(&row, now(), true),
            ["REPEATED", "RELAPSED", "WEAKEST_SKILL", "RECENT"]
        );
        assert_eq!(reasons(&facts(2, 3), now(), false), Vec::<&str>::new());
        assert_eq!(reasons(&facts(1, 2), now(), false), ["RECENT"]);
    }

    #[test]
    fn f09_r03_suggest_needs_three_right_on_three_days() {
        let day = |offset: i64| now() + time::Duration::days(offset);
        let hour = |offset: i64| now() + time::Duration::hours(offset);
        assert!(!suggest_fixed("fixing", &[day(0), day(1)]));
        assert!(!suggest_fixed("fixing", &[hour(0), hour(1), day(1)]));
        assert!(suggest_fixed("fixing", &[day(0), day(1), day(2)]));
        assert!(suggest_fixed("stable", &[day(0), day(1), day(2)]));
        assert!(!suggest_fixed("new", &[day(0), day(1), day(2)]));
        assert!(!suggest_fixed("fixed", &[day(0), day(1), day(2)]));
        assert!(!suggest_fixed("relapsed", &[day(0), day(1), day(2)]));
    }

    #[test]
    fn f09_r03_only_fixing_becomes_stable_and_nothing_becomes_fixed() {
        assert!(!becomes_stable("fixing", 1));
        assert!(becomes_stable("fixing", 2));
        assert!(becomes_stable("fixing", 30));
        assert!(!becomes_stable("stable", 30));
        assert!(!becomes_stable("new", 30));
        assert!(!becomes_stable("relapsed", 30));
    }

    #[test]
    fn f09_r02_the_cursor_round_trips_and_bad_ones_are_refused() {
        let position = Position {
            first: 820,
            second: 1_700_000_000_000,
            id: Uuid::from_u128(7),
        };
        assert_eq!(Position::decode(&position.encode()), Some(position));
        for bad in [
            "",
            "!!",
            &URL_SAFE_NO_PAD.encode("1:2"),
            &URL_SAFE_NO_PAD.encode("a:2:3"),
            &URL_SAFE_NO_PAD.encode("1:2:not-a-uuid"),
            &URL_SAFE_NO_PAD.encode(format!("1:2:{}:4", Uuid::from_u128(1))),
        ] {
            assert_eq!(Position::decode(bad), None, "{bad}");
        }
    }

    #[test]
    fn f09_r04_the_instance_cursor_keeps_the_microsecond() {
        let cursor = InstanceCursor {
            at: now() + time::Duration::microseconds(123_456),
            id: Uuid::from_u128(9),
        };
        assert_eq!(InstanceCursor::decode(&cursor.encode()), Some(cursor));
        assert_eq!(InstanceCursor::decode("x"), None);
        assert_eq!(InstanceCursor::decode(&URL_SAFE_NO_PAD.encode("12")), None);
    }

    fn scored(id: u128, count: i64, days_ago: i64) -> Scored {
        let mut row = facts(count, days_ago);
        row.id = Uuid::from_u128(id);
        score(row, now(), None)
    }

    #[test]
    fn f09_r02_equal_scores_go_by_last_seen_then_id() {
        let rows = vec![
            scored(3, 2, 1),
            scored(2, 2, 0),
            scored(1, 4, 0),
            scored(4, 2, 1),
        ];
        let listed = page(Tab::All, None, rows, None, 10);
        let ids: Vec<u128> = listed.items.iter().map(|s| s.facts.id.as_u128()).collect();
        assert_eq!(ids, [1, 2, 3, 4]);
    }

    #[test]
    fn f09_r02_paging_has_no_gap_and_no_duplicate() {
        let rows: Vec<Scored> = (1..=7)
            .map(|n| scored(n, i64::try_from(n).unwrap_or(1), 0))
            .collect();
        let mut seen = Vec::new();
        let mut after = None;
        loop {
            let listed = page(Tab::All, None, rows.clone(), after, 3);
            seen.extend(listed.items.iter().map(|s| s.facts.id.as_u128()));
            match listed.next {
                Some(next) => after = Some(next),
                None => break,
            }
        }
        assert_eq!(seen, [7, 6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn f09_r02_to_fix_needs_a_counted_error_in_the_window() {
        let mut old = scored(1, 1, 0);
        old.facts.count_14d = 0;
        let mut fixed = scored(2, 1, 0);
        fixed.facts.status = "fixed".to_owned();
        let recent = scored(3, 1, 0);
        let rows = vec![old.clone(), fixed.clone(), recent.clone()];
        let to_fix = page(Tab::ToFix, None, rows.clone(), None, 10);
        assert_eq!(to_fix.items.len(), 1);
        assert_eq!(page(Tab::All, None, rows.clone(), None, 10).items.len(), 3);
        assert_eq!(page(Tab::Fixed, None, rows, None, 10).items.len(), 1);
    }

    #[test]
    fn f09_r02_the_skill_filter_keeps_one_skill() {
        let mut other = scored(2, 1, 0);
        other.facts.skill = "reading".to_owned();
        let rows = vec![scored(1, 1, 0), other];
        assert_eq!(
            page(Tab::All, Some("reading"), rows, None, 10).items.len(),
            1
        );
    }
}
