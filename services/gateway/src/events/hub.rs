//! Delivery of stream messages. Every message of a user is remembered (in memory, for a short
//! while) whether or not a stream is open, so a reconnecting app can catch up.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use common::events::Clock;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::auth::unix_ms;
use crate::config::SseSettings;
use crate::domain::sse::{EventStore, Message, StoredEvent, format_id, parse_id, render_frame};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    #[error("the user already has the most streams allowed")]
    TooManyStreams,
}

struct StreamEntry {
    id: u64,
    user: Uuid,
    session: Uuid,
    sender: mpsc::Sender<String>,
}

struct State {
    store: EventStore,
    streams: Vec<StreamEntry>,
    next_stream_id: u64,
}

pub struct Hub {
    state: Mutex<State>,
    clock: Arc<dyn Clock>,
    settings: SseSettings,
    epoch: u64,
}

/// A registered stream. Dropping it unregisters the stream.
pub struct Subscription {
    pub frames: mpsc::Receiver<String>,
    hub: Arc<Hub>,
    id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.hub.remove(self.id);
    }
}

impl Hub {
    pub fn new(settings: SseSettings, clock: Arc<dyn Clock>) -> Arc<Self> {
        let epoch = unix_ms(clock.as_ref());
        Arc::new(Self {
            state: Mutex::new(State {
                store: EventStore::new(
                    settings.replay_window_ms,
                    settings.events_per_user,
                    settings.events_total,
                ),
                streams: Vec::new(),
                next_stream_id: 1,
            }),
            clock,
            settings,
            epoch,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn stream_count(&self, user: Uuid) -> usize {
        self.lock()
            .streams
            .iter()
            .filter(|entry| entry.user == user && !entry.sender.is_closed())
            .count()
    }

    /// Registers a stream for `user` (one device: `session`) and queues what it missed after
    /// `last_event_id`. Registration and replay happen under one lock, so a live message cannot
    /// slip in between them, and none is sent twice.
    pub fn open(
        self: &Arc<Self>,
        user: Uuid,
        session: Uuid,
        last_event_id: Option<&str>,
    ) -> Result<Subscription, OpenError> {
        let now = unix_ms(self.clock.as_ref());
        let capacity = self
            .settings
            .queue
            .max(self.settings.events_per_user)
            .max(1);
        let (sender, frames) = mpsc::channel(capacity);
        let mut state = self.lock();
        state.streams.retain(|entry| !entry.sender.is_closed());
        let open = state
            .streams
            .iter()
            .filter(|entry| entry.user == user)
            .count();
        if open >= self.settings.streams_per_user {
            return Err(OpenError::TooManyStreams);
        }
        if let Some((epoch, after)) = last_event_id.and_then(parse_id)
            && epoch == self.epoch
        {
            for stored in state.store.replay(user, after, session, now) {
                if sender.try_send(self.frame(&stored)).is_err() {
                    break;
                }
            }
        }
        let id = state.next_stream_id;
        state.next_stream_id += 1;
        state.streams.push(StreamEntry {
            id,
            user,
            session,
            sender,
        });
        drop(state);
        Ok(Subscription {
            frames,
            hub: Arc::clone(self),
            id,
        })
    }

    fn frame(&self, stored: &StoredEvent) -> String {
        render_frame(
            &format_id(self.epoch, stored.sequence),
            stored.name,
            &stored.data,
        )
    }

    fn remove(&self, id: u64) {
        self.lock().streams.retain(|entry| entry.id != id);
    }

    /// Remembers `message` for `user` and sends it to that user's open streams. A stream that
    /// cannot take it (its queue is full) is cut: the app reconnects and catches up. A
    /// `session.revoked` message goes to the stream of that session only, and ends it.
    pub fn publish(&self, user: Uuid, event_id: Uuid, message: &Message) {
        let now = unix_ms(self.clock.as_ref());
        let mut state = self.lock();
        let Some(stored) = state.store.push(user, event_id, message, now) else {
            return;
        };
        let frame = self.frame(&stored);
        state.streams.retain(|entry| {
            if !deliver_to(entry, user, &stored) {
                return true;
            }
            let sent = entry.sender.try_send(frame.clone()).is_ok();
            sent && stored.session.is_none()
        });
    }
}

/// The last gate before a message leaves: it belongs to this stream's user, and, when it is
/// meant for one session, to this stream's session.
fn deliver_to(entry: &StreamEntry, user: Uuid, stored: &StoredEvent) -> bool {
    entry.user == user && stored.is_for_session(entry.session)
}
