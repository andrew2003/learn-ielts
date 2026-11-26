//! Cursor paging shared by the lists: `limit`, an opaque `cursor`, newest first.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::problem::Problem;
use time::OffsetDateTime;
use uuid::Uuid;

use super::error::{ApiError, ApiResult};

pub const DEFAULT_LIMIT: i64 = 20;
pub const MAX_LIMIT: i64 = 100;

pub type After = Option<(OffsetDateTime, Uuid)>;

pub fn encode_cursor(at: OffsetDateTime, id: Uuid) -> String {
    let micros = at.unix_timestamp_nanos() / 1_000;
    URL_SAFE_NO_PAD.encode(format!("{micros}.{id}"))
}

pub fn decode_cursor(cursor: &str) -> Option<(OffsetDateTime, Uuid)> {
    let bytes = URL_SAFE_NO_PAD.decode(cursor).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let (micros, id) = text.split_once('.')?;
    let micros: i128 = micros.parse().ok()?;
    let at = OffsetDateTime::from_unix_timestamp_nanos(micros.checked_mul(1_000)?).ok()?;
    Some((at, Uuid::parse_str(id).ok()?))
}

pub fn bad_query() -> ApiError {
    ApiError::from(Problem::bad_request("The query is not valid."))
}

pub fn parse_limit(value: &str) -> ApiResult<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|n| (1..=MAX_LIMIT).contains(n))
        .ok_or_else(bad_query)
}

pub fn parse_cursor(value: &str) -> ApiResult<(OffsetDateTime, Uuid)> {
    decode_cursor(value).ok_or_else(bad_query)
}

/// One page of `rows`, which were read with `limit + 1`: the rows to show, the cursor of the
/// next page and whether there is one. `key` is the `(created_at, id)` of a row.
pub fn cut_page<T>(
    rows: Vec<T>,
    limit: i64,
    key: impl Fn(&T) -> (OffsetDateTime, Uuid),
) -> (Vec<T>, Option<String>, bool) {
    let wanted = usize::try_from(limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > wanted;
    let shown: Vec<T> = rows.into_iter().take(wanted).collect();
    let next = if has_more {
        shown.last().map(|row| {
            let (at, id) = key(row);
            encode_cursor(at, id)
        })
    } else {
        None
    };
    (shown, next, has_more)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_round_trips_and_garbage_is_refused() {
        let at = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let id = Uuid::now_v7();
        assert_eq!(decode_cursor(&encode_cursor(at, id)), Some((at, id)));
        assert_eq!(decode_cursor("not a cursor"), None);
        assert_eq!(decode_cursor(&URL_SAFE_NO_PAD.encode("12.nope")), None);
        assert_eq!(decode_cursor(&URL_SAFE_NO_PAD.encode("nodot")), None);
    }

    #[test]
    fn limits_run_from_one_to_one_hundred() {
        assert_eq!(parse_limit("1").unwrap(), 1);
        assert_eq!(parse_limit("100").unwrap(), 100);
        for bad in ["0", "101", "-1", "x", ""] {
            assert_eq!(parse_limit(bad).unwrap_err().status(), 400, "{bad}");
        }
    }

    #[test]
    fn the_extra_row_only_tells_there_is_a_next_page() {
        let at = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let rows: Vec<(OffsetDateTime, Uuid)> = (0..3).map(|_| (at, Uuid::now_v7())).collect();
        let (shown, next, more) = cut_page(rows.clone(), 2, |row| *row);
        assert_eq!(shown.len(), 2);
        assert!(more);
        assert_eq!(decode_cursor(&next.unwrap()), Some(shown[1]));
        let (shown, next, more) = cut_page(rows, 3, |row| *row);
        assert_eq!(shown.len(), 3);
        assert!(!more && next.is_none());
    }
}
