//! Checking the parts of an upload against what the file store really holds.

use common::problem::FieldError;

/// A part as the file store reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartInfo {
    pub n: i32,
    pub etag: String,
    pub size: u64,
}

/// A part the browser says it sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requested {
    pub n: i64,
    pub etag: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartsCheck {
    /// Every part is there and the sizes add up: the parts to join, as the store lists them.
    Ready(Vec<PartInfo>),
    /// Part numbers that are missing or whose ETag differs from what the store holds.
    Missing(Vec<i32>),
    /// The list itself is wrong (a number out of range or twice).
    BadRequest(Vec<FieldError>),
    /// The parts do not add up to the declared size, or one is larger than a part may be.
    SizeMismatch,
}

fn same_etag(a: &str, b: &str) -> bool {
    a.trim_matches('"') == b.trim_matches('"')
}

pub fn check_parts(
    part_count: i32,
    part_size: u64,
    size: u64,
    requested: &[Requested],
    stored: &[PartInfo],
) -> PartsCheck {
    let mut seen = std::collections::BTreeSet::new();
    let mut bad = Vec::new();
    for (index, item) in requested.iter().enumerate() {
        let in_range = item.n >= 1 && item.n <= i64::from(part_count);
        if !in_range || !seen.insert(item.n) {
            bad.push(FieldError::new(&format!("etags[{index}]"), "INVALID"));
        }
    }
    if !bad.is_empty() {
        return PartsCheck::BadRequest(bad);
    }
    let mut missing = Vec::new();
    let mut joined = Vec::new();
    for n in 1..=part_count {
        let sent = requested.iter().find(|item| item.n == i64::from(n));
        let held = stored.iter().find(|part| part.n == n);
        match (sent, held) {
            (Some(sent), Some(held)) if same_etag(&sent.etag, &held.etag) => {
                joined.push(held.clone());
            }
            _ => missing.push(n),
        }
    }
    if !missing.is_empty() {
        return PartsCheck::Missing(missing);
    }
    let total: u64 = joined.iter().map(|part| part.size).sum();
    if total != size || joined.iter().any(|part| part.size > part_size) {
        return PartsCheck::SizeMismatch;
    }
    PartsCheck::Ready(joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1_048_576;

    fn stored(sizes: &[u64]) -> Vec<PartInfo> {
        sizes
            .iter()
            .zip(1..)
            .map(|(size, n)| PartInfo {
                n,
                etag: format!("\"e{n}\""),
                size: *size,
            })
            .collect()
    }

    fn sent(numbers: &[i64]) -> Vec<Requested> {
        numbers
            .iter()
            .map(|n| Requested {
                n: *n,
                etag: format!("e{n}"),
            })
            .collect()
    }

    #[test]
    fn complete_parts_with_the_right_sizes_are_ready() {
        let held = stored(&[5 * MIB, 5 * MIB, MIB]);
        let check = check_parts(3, 5 * MIB, 11 * MIB, &sent(&[3, 1, 2]), &held);
        assert_eq!(check, PartsCheck::Ready(held));
    }

    #[test]
    fn f01_r09_parts_not_sent_or_not_stored_are_listed_by_number() {
        let held = stored(&[5 * MIB]);
        let check = check_parts(3, 5 * MIB, 11 * MIB, &sent(&[1]), &held);
        assert_eq!(check, PartsCheck::Missing(vec![2, 3]));
        let mut wrong = sent(&[1, 2, 3]);
        wrong[1].etag = "other".to_owned();
        let held = stored(&[5 * MIB, 5 * MIB, MIB]);
        assert_eq!(
            check_parts(3, 5 * MIB, 11 * MIB, &wrong, &held),
            PartsCheck::Missing(vec![2])
        );
    }

    #[test]
    fn numbers_out_of_range_or_repeated_are_a_bad_request() {
        let held = stored(&[5 * MIB]);
        let mut list = sent(&[1, 1, 9, 0]);
        list.push(Requested {
            n: -3,
            etag: "x".to_owned(),
        });
        let PartsCheck::BadRequest(errors) = check_parts(3, 5 * MIB, 11 * MIB, &list, &held) else {
            panic!("expected a bad request");
        };
        let fields: Vec<&str> = errors.iter().map(|e| e.field.as_str()).collect();
        assert_eq!(fields, ["etags[1]", "etags[2]", "etags[3]", "etags[4]"]);
    }

    #[test]
    fn f01_r29_a_total_that_differs_or_a_part_that_is_too_large_is_a_size_mismatch() {
        let bigger = stored(&[5 * MIB, 5 * MIB, 2 * MIB]);
        assert_eq!(
            check_parts(3, 5 * MIB, 11 * MIB, &sent(&[1, 2, 3]), &bigger),
            PartsCheck::SizeMismatch
        );
        let too_large = stored(&[6 * MIB, 4 * MIB, MIB]);
        assert_eq!(
            check_parts(3, 5 * MIB, 11 * MIB, &sent(&[1, 2, 3]), &too_large),
            PartsCheck::SizeMismatch
        );
    }
}
