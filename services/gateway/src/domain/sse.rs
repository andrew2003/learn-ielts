//! What the event stream carries: the mapping from a broker event to a stream message, the
//! message ids, and the short memory that lets a reconnecting app catch up.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use serde_json::{Map, Value, json};
use uuid::Uuid;

/// Events kept for a user that reconnects.
pub const REPLAY_WINDOW_MS: u64 = 15 * 60 * 1000;
pub const MAX_EVENTS_PER_USER: usize = 200;
pub const MAX_EVENTS_TOTAL: usize = 50_000;

pub const HEARTBEAT_FRAME: &str = ": keep-alive\n\n";
const IMPORT_JOB_PREFIX: &str = "import.";

/// The broker events the gateway turns into stream messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    JobCompleted,
    JobFailed,
    JobProgressed,
    ImportProgressed,
    SessionRevoked,
}

impl Kind {
    pub const ALL: [Self; 5] = [
        Self::JobCompleted,
        Self::JobFailed,
        Self::JobProgressed,
        Self::ImportProgressed,
        Self::SessionRevoked,
    ];

    pub const fn subject(self) -> &'static str {
        match self {
            Self::JobCompleted => "ai-media.job.completed.v1",
            Self::JobFailed => "ai-media.job.failed.v1",
            Self::JobProgressed => "ai-media.job.progressed.v1",
            Self::ImportProgressed => "content.import.progressed.v1",
            Self::SessionRevoked => "identity.session.revoked.v1",
        }
    }
}

/// A stream message ready to be stored and sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub name: &'static str,
    pub data: Value,
    /// Set for `session.revoked`: the message belongs to that session's stream only.
    pub session: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the event body does not have the expected fields")]
pub struct Malformed;

fn text<'a>(payload: &'a Value, field: &str) -> Result<&'a str, Malformed> {
    payload.get(field).and_then(Value::as_str).ok_or(Malformed)
}

fn resource(payload: &Value) -> Result<Value, Malformed> {
    let resource = payload.get("resource").ok_or(Malformed)?;
    Ok(json!({"type": text(resource, "type")?, "id": text(resource, "id")?}))
}

/// Takes only the fields the app is promised; anything else in the body is dropped on purpose,
/// so a field added later (or a private one) can never reach a browser. `Ok(None)` is a valid
/// event that is not for the app (an import job that `import.updated` already reports).
pub fn map_event(kind: Kind, payload: &Value) -> Result<Option<Message>, Malformed> {
    let message = match kind {
        Kind::JobCompleted => Message {
            name: "job.completed",
            data: json!({
                "job_id": text(payload, "job_id")?,
                "kind": text(payload, "kind")?,
                "resource": resource(payload)?,
            }),
            session: None,
        },
        Kind::JobFailed => Message {
            name: "job.failed",
            data: json!({
                "job_id": text(payload, "job_id")?,
                "kind": text(payload, "kind")?,
                "code": text(payload, "code")?,
                "resource": resource(payload)?,
            }),
            session: None,
        },
        Kind::JobProgressed => {
            let job_kind = text(payload, "kind")?;
            let progress = payload
                .get("progress")
                .filter(|v| v.is_number())
                .ok_or(Malformed)?;
            if job_kind.starts_with(IMPORT_JOB_PREFIX) {
                return Ok(None);
            }
            Message {
                name: "job.progressed",
                data: json!({
                    "job_id": text(payload, "job_id")?,
                    "kind": job_kind,
                    "progress": progress,
                }),
                session: None,
            }
        }
        Kind::ImportProgressed => Message {
            name: "import.updated",
            data: json!({
                "import_id": text(payload, "import_id")?,
                "step": text(payload, "step")?,
                "status": text(payload, "status")?,
            }),
            session: None,
        },
        Kind::SessionRevoked => {
            let session = Uuid::parse_str(text(payload, "session_id")?).map_err(|_| Malformed)?;
            Message {
                name: "session.revoked",
                data: Value::Object(Map::new()),
                session: Some(session),
            }
        }
    };
    Ok(Some(message))
}

/// `<epoch>-<sequence>`: the epoch is the start time of the gateway process, so an id from an
/// earlier run is recognised and nothing is replayed for it.
pub fn format_id(epoch: u64, sequence: u64) -> String {
    format!("{epoch}-{sequence}")
}

pub fn parse_id(text: &str) -> Option<(u64, u64)> {
    let (epoch, sequence) = text.trim().split_once('-')?;
    Some((epoch.parse().ok()?, sequence.parse().ok()?))
}

pub fn render_frame(id: &str, name: &str, data: &str) -> String {
    format!("id: {id}\nevent: {name}\ndata: {data}\n\n")
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredEvent {
    pub sequence: u64,
    pub at_ms: u64,
    pub event_id: Uuid,
    pub name: &'static str,
    pub data: Arc<str>,
    pub session: Option<Uuid>,
}

impl StoredEvent {
    /// Messages for one session (`session.revoked`) are not for the other streams of the user.
    pub fn is_for_session(&self, session: Uuid) -> bool {
        self.session.is_none_or(|owner| owner == session)
    }
}

/// Recent messages per user, in memory only. Messages are kept whether or not a stream is open.
#[derive(Debug)]
pub struct EventStore {
    window_ms: u64,
    per_user: usize,
    total_cap: usize,
    users: HashMap<Uuid, VecDeque<StoredEvent>>,
    /// Every stored message in the order it came: `(user, sequence, at_ms)`.
    order: VecDeque<(Uuid, u64, u64)>,
    total: usize,
    next_sequence: u64,
}

impl EventStore {
    pub fn new(window_ms: u64, per_user: usize, total_cap: usize) -> Self {
        Self {
            window_ms,
            per_user,
            total_cap,
            users: HashMap::new(),
            order: VecDeque::new(),
            total: 0,
            next_sequence: 1,
        }
    }

    pub fn total(&self) -> usize {
        self.total
    }

    /// Stores a message. `None` when this user already has the event (a broker that delivers
    /// twice must not make the app see it twice).
    pub fn push(
        &mut self,
        user: Uuid,
        event_id: Uuid,
        message: &Message,
        now_ms: u64,
    ) -> Option<StoredEvent> {
        self.drop_old(now_ms);
        let buffer = self.users.entry(user).or_default();
        if buffer.iter().any(|stored| stored.event_id == event_id) {
            return None;
        }
        let stored = StoredEvent {
            sequence: self.next_sequence,
            at_ms: now_ms,
            event_id,
            name: message.name,
            data: Arc::from(message.data.to_string()),
            session: message.session,
        };
        self.next_sequence += 1;
        buffer.push_back(stored.clone());
        self.order.push_back((user, stored.sequence, now_ms));
        self.total += 1;
        if buffer.len() > self.per_user {
            buffer.pop_front();
            self.total -= 1;
        }
        while self.total > self.total_cap && self.forget_front() {}
        Some(stored)
    }

    /// Messages of `user` after `after_sequence`, oldest first, inside the replay window.
    pub fn replay(
        &self,
        user: Uuid,
        after_sequence: u64,
        session: Uuid,
        now_ms: u64,
    ) -> Vec<StoredEvent> {
        self.users
            .get(&user)
            .into_iter()
            .flatten()
            .filter(|stored| {
                stored.sequence > after_sequence
                    && now_ms.saturating_sub(stored.at_ms) <= self.window_ms
                    && stored.is_for_session(session)
            })
            .cloned()
            .collect()
    }

    fn drop_old(&mut self, now_ms: u64) {
        while let Some(&(_, _, at_ms)) = self.order.front() {
            if now_ms.saturating_sub(at_ms) <= self.window_ms {
                break;
            }
            self.forget_front();
        }
    }

    /// Takes the oldest entry out of `order`. When its message is still stored (a per-user cap
    /// may have removed it already) the message goes too. `false` when there is no entry.
    fn forget_front(&mut self) -> bool {
        let Some((user, sequence, _)) = self.order.pop_front() else {
            return false;
        };
        if let Some(buffer) = self.users.get_mut(&user)
            && buffer
                .front()
                .is_some_and(|stored| stored.sequence == sequence)
        {
            buffer.pop_front();
            self.total -= 1;
            if buffer.is_empty() {
                self.users.remove(&user);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(name: &'static str) -> Message {
        Message {
            name,
            data: json!({}),
            session: None,
        }
    }

    #[test]
    fn mapping_keeps_only_the_promised_fields() {
        let payload = json!({
            "job_id": "j1", "kind": "writing.grade", "requested_by": "u", "essay": "secret",
            "resource": {"type": "attempt", "id": "a1", "key": "secret"}, "result_version": 3,
        });
        let message = map_event(Kind::JobCompleted, &payload).unwrap().unwrap();
        assert_eq!(message.name, "job.completed");
        assert_eq!(
            message.data,
            json!({"job_id": "j1", "kind": "writing.grade", "resource": {"type": "attempt", "id": "a1"}})
        );
    }

    #[test]
    fn every_kind_has_its_name_and_fields() {
        let failed = json!({"job_id": "j", "kind": "k", "code": "C", "retryable": true,
            "resource": {"type": "t", "id": "i"}});
        let message = map_event(Kind::JobFailed, &failed).unwrap();
        assert_eq!(message.unwrap().data["code"], "C");
        let progressed = json!({"job_id": "j", "kind": "writing.grade", "progress": 0.5, "x": 1});
        let message = map_event(Kind::JobProgressed, &progressed).unwrap();
        assert_eq!(
            message.unwrap().data,
            json!({"job_id": "j", "kind": "writing.grade", "progress": 0.5})
        );
        let import = json!({"import_id": "i", "step": "ocr", "status": "running", "progress": 3});
        let message = map_event(Kind::ImportProgressed, &import).unwrap();
        let message = message.unwrap();
        assert_eq!(message.name, "import.updated");
        assert_eq!(
            message.data,
            json!({"import_id": "i", "step": "ocr", "status": "running"})
        );
        let session = Uuid::from_u128(7);
        let revoked = json!({"user_id": Uuid::from_u128(1), "session_id": session, "device_id": Uuid::from_u128(2)});
        let message = map_event(Kind::SessionRevoked, &revoked).unwrap();
        let message = message.unwrap();
        assert_eq!(message.data, json!({}));
        assert_eq!(message.session, Some(session));
    }

    #[test]
    fn import_jobs_are_skipped_not_failed() {
        let payload = json!({"job_id": "j", "kind": "import.ocr", "progress": 0.1});
        assert_eq!(map_event(Kind::JobProgressed, &payload).unwrap(), None);
    }

    #[test]
    fn a_body_without_the_fields_is_malformed() {
        for kind in Kind::ALL {
            assert_eq!(map_event(kind, &json!({})), Err(Malformed), "{kind:?}");
            assert_eq!(map_event(kind, &json!("x")), Err(Malformed), "{kind:?}");
        }
        let bad_session = json!({"session_id": "not-a-uuid"});
        assert_eq!(
            map_event(Kind::SessionRevoked, &bad_session),
            Err(Malformed)
        );
    }

    #[test]
    fn ids_round_trip_and_garbage_is_refused() {
        assert_eq!(format_id(17, 3), "17-3");
        assert_eq!(parse_id("17-3"), Some((17, 3)));
        for text in ["", "x", "1-", "-1", "1-2-3x", "a-b", "17"] {
            assert_eq!(parse_id(text), None, "{text:?}");
        }
    }

    #[test]
    fn frames_have_the_wire_shape() {
        assert_eq!(
            render_frame("1-2", "job.completed", "{}"),
            "id: 1-2\nevent: job.completed\ndata: {}\n\n"
        );
    }

    #[test]
    fn replay_is_ordered_per_user_and_after_the_given_sequence() {
        let mut store = EventStore::new(REPLAY_WINDOW_MS, 200, 1000);
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let session = Uuid::from_u128(9);
        let first = store
            .push(a, Uuid::from_u128(11), &message("job.completed"), 0)
            .unwrap();
        store
            .push(a, Uuid::from_u128(12), &message("job.failed"), 1)
            .unwrap();
        store
            .push(b, Uuid::from_u128(13), &message("job.completed"), 2)
            .unwrap();
        store
            .push(a, Uuid::from_u128(14), &message("import.updated"), 3)
            .unwrap();
        let names: Vec<_> = store
            .replay(a, first.sequence, session, 4)
            .iter()
            .map(|event| event.name)
            .collect();
        assert_eq!(names, ["job.failed", "import.updated"]);
        assert_eq!(store.replay(b, 0, session, 4).len(), 1);
        assert!(store.replay(Uuid::from_u128(3), 0, session, 4).is_empty());
    }

    #[test]
    fn the_same_event_id_is_stored_once() {
        let mut store = EventStore::new(REPLAY_WINDOW_MS, 200, 1000);
        let user = Uuid::from_u128(1);
        assert!(
            store
                .push(user, Uuid::from_u128(5), &message("job.failed"), 0)
                .is_some()
        );
        assert!(
            store
                .push(user, Uuid::from_u128(5), &message("job.failed"), 1)
                .is_none()
        );
        assert_eq!(store.total(), 1);
    }

    #[test]
    fn old_events_are_not_replayed_and_are_dropped() {
        let mut store = EventStore::new(REPLAY_WINDOW_MS, 200, 1000);
        let user = Uuid::from_u128(1);
        store
            .push(user, Uuid::from_u128(5), &message("job.failed"), 0)
            .unwrap();
        let session = Uuid::from_u128(9);
        assert_eq!(store.replay(user, 0, session, REPLAY_WINDOW_MS).len(), 1);
        assert!(
            store
                .replay(user, 0, session, REPLAY_WINDOW_MS + 1)
                .is_empty()
        );
        store
            .push(
                user,
                Uuid::from_u128(6),
                &message("job.failed"),
                REPLAY_WINDOW_MS + 1,
            )
            .unwrap();
        assert_eq!(store.total(), 1);
    }

    #[test]
    fn caps_drop_the_oldest_first() {
        let mut store = EventStore::new(REPLAY_WINDOW_MS, 3, 5);
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let session = Uuid::from_u128(9);
        for n in 0..4 {
            store
                .push(
                    a,
                    Uuid::from_u128(100 + n),
                    &message("job.failed"),
                    n as u64,
                )
                .unwrap();
        }
        let kept: Vec<_> = store
            .replay(a, 0, session, 10)
            .iter()
            .map(|e| e.sequence)
            .collect();
        assert_eq!(kept, [2, 3, 4]);
        for n in 0..4 {
            store
                .push(
                    b,
                    Uuid::from_u128(200 + n),
                    &message("job.failed"),
                    10 + n as u64,
                )
                .unwrap();
        }
        assert!(store.total() <= 5);
        assert_eq!(store.replay(b, 0, session, 14).len(), 3);
        assert_eq!(store.replay(a, 0, session, 14).len(), 2);
    }

    #[test]
    fn session_revoked_belongs_to_one_session() {
        let mut store = EventStore::new(REPLAY_WINDOW_MS, 200, 1000);
        let user = Uuid::from_u128(1);
        let (mine, other) = (Uuid::from_u128(7), Uuid::from_u128(8));
        let revoked = Message {
            name: "session.revoked",
            data: json!({}),
            session: Some(mine),
        };
        store.push(user, Uuid::from_u128(5), &revoked, 0).unwrap();
        assert_eq!(store.replay(user, 0, mine, 1).len(), 1);
        assert!(store.replay(user, 0, other, 1).is_empty());
    }
}
