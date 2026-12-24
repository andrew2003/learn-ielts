//! The record of administrative changes. A row is written in the transaction of the change it
//! describes and the table never lets it go. Nothing a learner wrote can enter: apart from the
//! reason an administrator types, every value is an id, a checked code, a number or a flag.

use axum::Json;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::auth::{INTERNAL_AUTH_HEADER, InternalKey, Role};
use crate::problem::{FieldError, Problem, code};
use crate::trace;

pub const MAX_REASON_CHARS: usize = 200;
const MAX_CODE_CHARS: usize = 64;
const DEFAULT_PAGE_SIZE: i64 = 20;
const MAX_PAGE_SIZE: i64 = 100;
const SYSTEM_ROLE: &str = "system";

/// A short name from a closed vocabulary: letters, digits and `_ . : -` only, so a sentence or
/// an email address cannot pass for one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Code(String);

impl Code {
    pub fn new(text: &str) -> Option<Self> {
        let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-');
        ((1..=MAX_CODE_CHARS).contains(&text.len()) && text.chars().all(allowed))
            .then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<Uuid> for Code {
    fn from(id: Uuid) -> Self {
        Self(id.to_string())
    }
}

/// What may be kept of the state before and after a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Value {
    Id(Uuid),
    Code(Code),
    Int(i64),
    Bool(bool),
    List(Vec<Value>),
}

pub type Fields = Vec<(&'static str, Value)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Person {
        id: Uuid,
        role: Role,
    },
    /// A command run on the server.
    System,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub actor: Actor,
    pub action: &'static str,
    pub target_type: &'static str,
    pub target_id: Code,
    pub before: Fields,
    pub after: Fields,
    /// Typed by the administrator; cut to [`MAX_REASON_CHARS`].
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct Row {
    pub id: Uuid,
    #[sqlx(skip)]
    pub at: String,
    pub actor_id: Option<Uuid>,
    pub actor_role: String,
    pub action: String,
    pub target_type: String,
    pub target_id: String,
    pub before: Option<serde_json::Value>,
    pub after: Option<serde_json::Value>,
    pub reason: Option<String>,
    pub trace_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Page {
    pub items: Vec<Row>,
    pub next_cursor: Option<String>,
}

/// Position of the last row of a page.
pub type Cursor = (OffsetDateTime, Uuid);

#[derive(Debug, Clone)]
pub struct Filter {
    pub action: Option<String>,
    pub actor_id: Option<Uuid>,
    pub cursor: Option<Cursor>,
    pub limit: i64,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            action: None,
            actor_id: None,
            cursor: None,
            limit: DEFAULT_PAGE_SIZE,
        }
    }
}

fn object(fields: &Fields) -> Result<Option<serde_json::Value>, sqlx::Error> {
    if fields.is_empty() {
        return Ok(None);
    }
    let mut map = serde_json::Map::new();
    for (name, value) in fields {
        let value =
            serde_json::to_value(value).map_err(|error| sqlx::Error::Encode(error.into()))?;
        map.insert((*name).to_owned(), value);
    }
    Ok(Some(map.into()))
}

/// Adds the row for a change. Pass the transaction that makes the change, so that neither
/// exists without the other.
pub async fn record(
    connection: &mut PgConnection,
    id: Uuid,
    at: OffsetDateTime,
    entry: &Entry,
) -> Result<(), sqlx::Error> {
    let (actor_id, actor_role) = match entry.actor {
        Actor::Person { id, role } => (Some(id), role.as_str()),
        Actor::System => (None, SYSTEM_ROLE),
    };
    let reason = entry
        .reason
        .as_deref()
        .map(|text| text.chars().take(MAX_REASON_CHARS).collect::<String>());
    sqlx::query(
        "INSERT INTO audit_log (id, at, actor_id, actor_role, action, target_type, target_id, \
         before, after, reason, trace_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(id)
    .bind(at)
    .bind(actor_id)
    .bind(actor_role)
    .bind(entry.action)
    .bind(entry.target_type)
    .bind(entry.target_id.as_str())
    .bind(object(&entry.before)?)
    .bind(object(&entry.after)?)
    .bind(reason)
    .bind(trace::current())
    .execute(connection)
    .await?;
    Ok(())
}

pub fn encode_cursor((at, id): Cursor) -> String {
    let micros = at.unix_timestamp_nanos() / 1000;
    URL_SAFE_NO_PAD.encode(format!("{micros}.{id}"))
}

pub fn decode_cursor(text: &str) -> Option<Cursor> {
    let decoded = String::from_utf8(URL_SAFE_NO_PAD.decode(text).ok()?).ok()?;
    let (micros, id) = decoded.split_once('.')?;
    let nanos = micros.parse::<i128>().ok()?.checked_mul(1000)?;
    let at = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
    Some((at, Uuid::parse_str(id).ok()?))
}

#[derive(sqlx::FromRow)]
struct Stored {
    at: OffsetDateTime,
    #[sqlx(flatten)]
    row: Row,
}

/// Rows that pass the filter, newest first.
pub async fn list(pool: &PgPool, filter: &Filter) -> Result<Page, sqlx::Error> {
    let (after_at, after_id) = filter.cursor.unzip();
    let mut found: Vec<Stored> = sqlx::query_as(
        "SELECT id, at, actor_id, actor_role, action, target_type, target_id, before, after, \
         reason, trace_id FROM audit_log \
         WHERE ($1::text IS NULL OR action = $1) \
           AND ($2::uuid IS NULL OR actor_id = $2) \
           AND ($3::timestamptz IS NULL OR (at, id) < ($3, $4)) \
         ORDER BY at DESC, id DESC LIMIT $5",
    )
    .bind(filter.action.as_deref())
    .bind(filter.actor_id)
    .bind(after_at)
    .bind(after_id)
    .bind(filter.limit + 1)
    .fetch_all(pool)
    .await?;
    let size = usize::try_from(filter.limit).unwrap_or(usize::MAX);
    let more = found.len() > size;
    found.truncate(size);
    let next_cursor = found
        .last()
        .filter(|_| more)
        .map(|last| encode_cursor((last.at, last.row.id)));
    let items = found
        .into_iter()
        .map(|stored| {
            let at = stored
                .at
                .format(&Rfc3339)
                .map_err(|error| sqlx::Error::Decode(error.into()))?;
            Ok(Row { at, ..stored.row })
        })
        .collect::<Result<_, sqlx::Error>>()?;
    Ok(Page { items, next_cursor })
}

fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let hex = [rest.next()?, rest.next()?];
        let hex = std::str::from_utf8(&hex).ok()?;
        bytes.push(u8::from_str_radix(hex, 16).ok()?);
    }
    String::from_utf8(bytes).ok()
}

fn filter_of(uri: &Uri) -> Result<Filter, Box<Problem>> {
    let mut filter = Filter::default();
    let pairs = uri.query().unwrap_or_default().split('&');
    for pair in pairs.filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let invalid = || Box::new(Problem::validation(vec![FieldError::new(name, "INVALID")]));
        let value = percent_decode(value).ok_or_else(invalid)?;
        match name {
            "limit" => {
                filter.limit = value
                    .parse()
                    .ok()
                    .filter(|limit| (1..=MAX_PAGE_SIZE).contains(limit))
                    .ok_or_else(invalid)?;
            }
            "cursor" => filter.cursor = Some(decode_cursor(&value).ok_or_else(invalid)?),
            "action" => filter.action = Some(Code::new(&value).ok_or_else(invalid)?.0),
            "actor_id" => {
                filter.actor_id = Some(Uuid::parse_str(&value).map_err(|_| invalid())?);
            }
            _ => {}
        }
    }
    Ok(filter)
}

fn require_admin(
    key: &InternalKey,
    now: OffsetDateTime,
    headers: &HeaderMap,
) -> Result<(), Box<Problem>> {
    let claims = headers
        .get(INTERNAL_AUTH_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|token| key.verify(token, now).ok())
        .filter(|claims| claims.user().is_some())
        .ok_or_else(|| Box::new(Problem::unauthenticated()))?;
    if claims.roles.contains(&Role::Admin) {
        Ok(())
    } else {
        Err(Box::new(Problem::new(
            StatusCode::FORBIDDEN,
            code::FORBIDDEN,
            "This is for administrators.",
        )))
    }
}

/// Answers `GET /api/v1/admin/audit/{service}` from the service's own log.
pub async fn serve(
    pool: &PgPool,
    key: &InternalKey,
    now: OffsetDateTime,
    headers: &HeaderMap,
    uri: &Uri,
) -> Response {
    let filter = match require_admin(key, now, headers).and_then(|()| filter_of(uri)) {
        Ok(filter) => filter,
        Err(problem) => return (*problem).into_response(),
    };
    match list(pool, &filter).await {
        Ok(page) => ([(header::CACHE_CONTROL, "private, no-store")], Json(page)).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "the audit log could not be read");
            Problem::internal().into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f14_r06_audit_takes_no_free_text() {
        for text in [
            "The learner wrote this sentence.",
            "two words",
            "learner@example.test",
            "",
            "réponse",
            "line\nbreak",
        ] {
            assert_eq!(Code::new(text), None, "{text:?}");
        }
        assert_eq!(Code::new(&"a".repeat(MAX_CODE_CHARS + 1)), None);
        assert!(Code::new(&"a".repeat(MAX_CODE_CHARS)).is_some());
        assert!(Code::new("writing.grade:3_beta-1").is_some());
        assert_eq!(
            Code::from(Uuid::from_u128(1)).as_str(),
            "00000000-0000-0000-0000-000000000001"
        );
    }

    #[test]
    fn a_bad_query_names_the_parameter() {
        for (query, field) in [
            ("limit=0", "limit"),
            ("limit=101", "limit"),
            ("cursor=%21", "cursor"),
            ("action=two+words", "action"),
            ("actor_id=me", "actor_id"),
            ("action=%zz", "action"),
        ] {
            let uri: Uri = format!("/x?{query}").parse().unwrap();
            let problem = filter_of(&uri).unwrap_err();
            assert_eq!(
                problem.errors,
                [FieldError::new(field, "INVALID")],
                "{query}"
            );
        }
        let uri: Uri = "/x?limit=5&action=ai.profile%3Aadvance&other=1"
            .parse()
            .unwrap();
        let filter = filter_of(&uri).unwrap();
        assert_eq!(filter.limit, 5);
        assert_eq!(filter.action.as_deref(), Some("ai.profile:advance"));
    }
}
