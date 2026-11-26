//! How stored values are written in answers.

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// UTC, ISO 8601.
pub fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}
