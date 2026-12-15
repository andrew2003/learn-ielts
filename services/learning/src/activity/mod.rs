//! Minutes of study from the spans the web sends (F12-R02). Pure: no database, no clock.

use time::OffsetDateTime;

/// Sorts the spans and joins those that overlap or touch. Spans of no length are dropped.
pub fn merge_intervals(
    spans: &[(OffsetDateTime, OffsetDateTime)],
) -> Vec<(OffsetDateTime, OffsetDateTime)> {
    let mut sorted: Vec<_> = spans
        .iter()
        .copied()
        .filter(|(from, to)| from < to)
        .collect();
    sorted.sort();
    let mut merged: Vec<(OffsetDateTime, OffsetDateTime)> = Vec::with_capacity(sorted.len());
    for (from, to) in sorted {
        match merged.last_mut() {
            Some(last) if from <= last.1 => {
                if to > last.1 {
                    last.1 = to;
                }
            }
            _ => merged.push((from, to)),
        }
    }
    merged
}

/// Whole seconds of merged spans that fall inside the period.
pub fn seconds_in(
    merged: &[(OffsetDateTime, OffsetDateTime)],
    period_from: OffsetDateTime,
    period_to: OffsetDateTime,
) -> i64 {
    merged
        .iter()
        .map(|&(from, to)| {
            let start = from.max(period_from);
            let end = to.min(period_to);
            if start < end {
                (end - start).whole_seconds()
            } else {
                0
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    type Span = (OffsetDateTime, OffsetDateTime);

    fn span(from: OffsetDateTime, to: OffsetDateTime) -> Span {
        (from, to)
    }

    #[test]
    fn merge_table() {
        let a = datetime!(2026-12-14 10:00 UTC);
        let m = |minutes: i64| a + time::Duration::minutes(minutes);
        assert!(merge_intervals(&[]).is_empty());
        assert_eq!(merge_intervals(&[span(m(0), m(5))]), [span(m(0), m(5))]);
        assert_eq!(
            merge_intervals(&[span(m(0), m(30)), span(m(5), m(10))]),
            [span(m(0), m(30))]
        );
        assert_eq!(
            merge_intervals(&[span(m(5), m(25)), span(m(0), m(20))]),
            [span(m(0), m(25))]
        );
        assert_eq!(
            merge_intervals(&[span(m(10), m(20)), span(m(0), m(10))]),
            [span(m(0), m(20))]
        );
        assert_eq!(
            merge_intervals(&[span(m(30), m(40)), span(m(0), m(10))]),
            [span(m(0), m(10)), span(m(30), m(40))]
        );
        assert!(merge_intervals(&[span(m(3), m(3))]).is_empty());
    }

    #[test]
    fn seconds_are_clipped_to_the_period() {
        let a = datetime!(2026-12-14 10:00 UTC);
        let m = |minutes: i64| a + time::Duration::minutes(minutes);
        let merged = merge_intervals(&[span(m(0), m(25))]);
        assert_eq!(seconds_in(&merged, m(-60), m(60)), 1500);
        assert_eq!(seconds_in(&merged, m(10), m(60)), 900);
        assert_eq!(seconds_in(&merged, m(30), m(60)), 0);
    }
}
