//! JSON shapes of the contract (`Me`, `Session`) and time formatting.

use common::auth::Role;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::store::accounts::UserRecord;

/// UTC, ISO 8601.
pub fn rfc3339(at: OffsetDateTime) -> String {
    at.to_offset(time::UtcOffset::UTC)
        .format(&Rfc3339)
        .unwrap_or_default()
}

pub fn me(user: &UserRecord, roles: &[Role], groups: &[String]) -> Value {
    json!({
        "id": user.id,
        "email": user.email,
        "display_name": user.display_name,
        "roles": roles.iter().map(|role| role.as_str()).collect::<Vec<_>>(),
        "groups": groups,
        "tz": user.tz,
        "locale": user.locale,
    })
}

/// The body of a sign-in or refresh answer. The tokens travel only in cookies.
pub fn session(
    session_id: Uuid,
    device_id: Uuid,
    access_expires_at: OffsetDateTime,
    me: Value,
) -> Value {
    json!({
        "session_id": session_id,
        "device_id": device_id,
        "access_expires_at": rfc3339(access_expires_at),
        "user": me,
    })
}

pub fn etag(version: i32) -> String {
    format!("\"{version}\"")
}
