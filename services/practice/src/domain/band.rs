//! The band table: rows of right answers and the band they give. Data, not code: a table is a
//! list of rows that is checked before it is stored.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Number of questions the table is made for.
pub const EXAM_QUESTIONS: i32 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BandRow {
    pub band: f32,
    pub min_raw: i32,
    pub max_raw: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowsError {
    /// The value is not a list of `{band, min_raw, max_raw}`.
    Shape,
    Empty,
    /// A band that is not from 0 to 9 in steps of one half.
    Band,
    /// `min_raw` above `max_raw`, or a range outside 0 to 40.
    Range,
    /// Two rows share a raw score.
    Overlap,
}

fn is_band(band: f32) -> bool {
    (0.0..=9.0).contains(&band) && ((band * 2.0).round() - band * 2.0).abs() < 1e-4
}

/// The rows of a table, checked: bands from 0 to 9 in steps of 0.5, `min_raw <= max_raw`, ranges
/// inside 0 to 40, no overlap. Gaps are allowed (a raw score in a gap has no band).
pub fn validate_rows(value: &Value) -> Result<Vec<BandRow>, RowsError> {
    let rows: Vec<BandRow> = serde_json::from_value(value.clone()).map_err(|_| RowsError::Shape)?;
    if rows.is_empty() {
        return Err(RowsError::Empty);
    }
    for row in &rows {
        if !is_band(row.band) {
            return Err(RowsError::Band);
        }
        if row.min_raw > row.max_raw || row.min_raw < 0 || row.max_raw > EXAM_QUESTIONS {
            return Err(RowsError::Range);
        }
    }
    let mut sorted = rows.clone();
    sorted.sort_by_key(|row| row.min_raw);
    if sorted
        .windows(2)
        .any(|pair| pair[1].min_raw <= pair[0].max_raw)
    {
        return Err(RowsError::Overlap);
    }
    Ok(rows)
}

/// The band of `raw`, or `None` when no row covers it.
pub fn lookup(rows: &[BandRow], raw: i32) -> Option<f32> {
    rows.iter()
        .find(|row| (row.min_raw..=row.max_raw).contains(&raw))
        .map(|row| row.band)
}

/// The lowest raw score any row covers.
pub fn lowest_raw(rows: &[BandRow]) -> Option<i32> {
    rows.iter().map(|row| row.min_raw).min()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rows() -> Vec<BandRow> {
        validate_rows(&json!([
            {"band": 7.0, "min_raw": 30, "max_raw": 31},
            {"band": 6.5, "min_raw": 26, "max_raw": 29},
        ]))
        .unwrap()
    }

    #[test]
    fn a_score_finds_its_band() {
        let rows = rows();
        assert_eq!(lookup(&rows, 30), Some(7.0));
        assert_eq!(lookup(&rows, 26), Some(6.5));
        assert_eq!(lookup(&rows, 25), None);
        assert_eq!(lookup(&rows, 32), None);
        assert_eq!(lowest_raw(&rows), Some(26));
    }

    #[test]
    fn f02_r21_bad_rows_are_refused() {
        let cases = [
            (json!({}), RowsError::Shape),
            (json!([{"band": 7.0}]), RowsError::Shape),
            (json!([]), RowsError::Empty),
            (
                json!([{"band": 7.0, "min_raw": 30, "max_raw": 32}, {"band": 6.5, "min_raw": 32, "max_raw": 35}]),
                RowsError::Overlap,
            ),
            (
                json!([{"band": 7.0, "min_raw": 31, "max_raw": 30}]),
                RowsError::Range,
            ),
            (
                json!([{"band": 7.0, "min_raw": 30, "max_raw": 41}]),
                RowsError::Range,
            ),
            (
                json!([{"band": 7.0, "min_raw": -1, "max_raw": 3}]),
                RowsError::Range,
            ),
            (
                json!([{"band": 7.3, "min_raw": 30, "max_raw": 31}]),
                RowsError::Band,
            ),
            (
                json!([{"band": 9.5, "min_raw": 30, "max_raw": 31}]),
                RowsError::Band,
            ),
            (
                json!([{"band": -0.5, "min_raw": 30, "max_raw": 31}]),
                RowsError::Band,
            ),
        ];
        for (value, expected) in cases {
            assert_eq!(validate_rows(&value), Err(expected), "{value}");
        }
    }

    #[test]
    fn a_gap_between_rows_is_allowed() {
        let rows = validate_rows(&json!([
            {"band": 8.0, "min_raw": 35, "max_raw": 36},
            {"band": 7.0, "min_raw": 30, "max_raw": 31},
        ]))
        .unwrap();
        assert_eq!(lookup(&rows, 33), None);
    }
}
