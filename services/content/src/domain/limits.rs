//! Size limits and fixed durations of uploads. The admin-editable table comes later; these are
//! the defaults.

use std::time::Duration;

use super::filetype::Kind;

/// 1 MiB. "MB" in the requirements is read the more generous way.
pub const MIB: u64 = 1_048_576;

/// The smallest part the file store accepts, except the last one.
pub const MIN_PART_BYTES: u64 = 5 * MIB;
pub const DEFAULT_PART_BYTES: u64 = 8 * MIB;
/// The file store's own limit on the size of one part.
pub const MAX_PART_BYTES: u64 = 5 * 1024 * MIB;
/// The file store's own limit on the number of parts.
pub const MAX_PARTS: u64 = 10_000;

pub const MAX_OPEN_UPLOADS: i64 = 20;
pub const OPEN_UPLOADS_RETRY_AFTER_SECS: u64 = 60;
pub const PART_LINK_TTL: Duration = Duration::from_secs(60 * 60);
pub const UPLOAD_TTL: Duration = Duration::from_secs(24 * 60 * 60);
pub const AUDIO_LINK_TTL: Duration = Duration::from_secs(4 * 60 * 60);
pub const PAGE_LINK_TTL: Duration = Duration::from_secs(10 * 60);
/// What is read of an object to check its type.
pub const HEAD_BYTES: usize = 4096;
pub const MAX_FILES_PER_IMPORT: usize = 50;

/// Largest file of a kind, in bytes (F01-R30).
pub fn max_bytes(kind: Kind) -> u64 {
    let mib = match kind {
        Kind::Pdf => 200,
        Kind::Audio => 150,
        Kind::Image => 20,
        Kind::Word => 50,
    };
    mib * MIB
}

/// How many parts a file of `size` bytes is cut into.
pub fn part_count(size: u64, part_size: u64) -> u64 {
    size.div_ceil(part_size.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f01_r30_limits_are_in_mib_by_kind() {
        assert_eq!(max_bytes(Kind::Pdf), 200 * 1_048_576);
        assert_eq!(max_bytes(Kind::Audio), 150 * 1_048_576);
        assert_eq!(max_bytes(Kind::Image), 20 * 1_048_576);
        assert_eq!(max_bytes(Kind::Word), 50 * 1_048_576);
    }

    #[test]
    fn parts_are_counted_with_a_short_last_one() {
        assert_eq!(part_count(1, 8 * MIB), 1);
        assert_eq!(part_count(8 * MIB, 8 * MIB), 1);
        assert_eq!(part_count(8 * MIB + 1, 8 * MIB), 2);
        assert_eq!(part_count(11 * MIB, 5 * MIB), 3);
    }
}
