//! The event envelope on NATS: headers carry the metadata, the body is the JSON payload.

pub const MESSAGE_ID: &str = "Nats-Msg-Id";
pub const EVENT_ID: &str = "Event-Id";
pub const OCCURRED_AT: &str = "Occurred-At";
pub const USER_ID: &str = "User-Id";
pub const TRACE_ID: &str = "Trace-Id";
pub const SCHEMA_VERSION: &str = "Schema-Version";
