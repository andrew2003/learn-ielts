//! Plain NATS subscriptions (no stream or consumer has to exist, and nothing is stored here).

use std::sync::Arc;
use std::time::Duration;

use async_nats::Message;
use common::events::{Clock, Delivery, ReceivedEvent};
use futures_util::StreamExt;
use tokio::task::JoinHandle;

use super::hub::Hub;
use crate::auth::{Auth, unix_ms};
use crate::domain::sse::{Kind, map_event};

/// How long the start waits for the broker to confirm the subscriptions.
const SUBSCRIBE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(2);

/// A connection to the broker with the five subscriptions running.
pub struct Listener {
    client: async_nats::Client,
    tasks: Vec<JoinHandle<()>>,
}

impl Listener {
    pub fn is_connected(&self) -> bool {
        self.client.connection_state() == async_nats::connection::State::Connected
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Connects (without waiting for the broker to be there) and subscribes to every subject.
/// The subscriptions are confirmed before this returns, so a revocation that happens while the
/// start-up list is read is not missed.
pub async fn spawn(
    url: &str,
    prefix: Option<&str>,
    hub: Arc<Hub>,
    auth: Arc<Auth>,
    clock: Arc<dyn Clock>,
) -> Option<Listener> {
    let options = async_nats::ConnectOptions::new().retry_on_initial_connect();
    let client = match options.connect(url).await {
        Ok(client) => client,
        Err(error) => {
            tracing::error!(error = %error, "cannot set up the broker connection");
            return None;
        }
    };
    let mut tasks = Vec::new();
    for kind in Kind::ALL {
        let subject = match prefix {
            Some(prefix) => format!("{prefix}.{}", kind.subject()),
            None => kind.subject().to_owned(),
        };
        let mut subscription = match client.subscribe(subject).await {
            Ok(subscription) => subscription,
            Err(error) => {
                tracing::error!(error = %error, "cannot subscribe to events");
                return None;
            }
        };
        let (hub, auth, clock) = (hub.clone(), auth.clone(), clock.clone());
        tasks.push(tokio::spawn(async move {
            while let Some(message) = subscription.next().await {
                handle(kind, &message, &hub, &auth, clock.as_ref());
            }
        }));
    }
    if tokio::time::timeout(SUBSCRIBE_CONFIRM_TIMEOUT, client.flush())
        .await
        .is_err()
    {
        tracing::warn!("the broker did not confirm the subscriptions in time");
    }
    Some(Listener { client, tasks })
}

fn delivery_of(message: &Message) -> Delivery {
    let headers = message
        .headers
        .as_ref()
        .map(|map| {
            map.iter()
                .flat_map(|(name, values)| {
                    values
                        .iter()
                        .map(move |value| (name.to_string(), value.as_str().to_owned()))
                })
                .collect()
        })
        .unwrap_or_default();
    Delivery {
        subject: message.subject.to_string(),
        headers,
        payload: message.payload.to_vec(),
        delivery_count: 1,
    }
}

/// One broker message. Whatever is wrong with it is logged without its content and dropped.
fn handle(kind: Kind, message: &Message, hub: &Hub, auth: &Auth, clock: &dyn Clock) {
    let delivery = delivery_of(message);
    let Ok(event) = ReceivedEvent::parse(&delivery) else {
        tracing::warn!(
            event = kind.subject(),
            "an event with unreadable headers or body was dropped"
        );
        return;
    };
    let stream_message = match map_event(kind, &event.payload) {
        Ok(Some(message)) => message,
        Ok(None) => return,
        Err(_) => {
            tracing::warn!(
                event = kind.subject(),
                "an event with unexpected fields was dropped"
            );
            return;
        }
    };
    if let Some(session) = stream_message.session {
        let occurred = u64::try_from(event.occurred_at.unix_timestamp_nanos() / 1_000_000)
            .unwrap_or_else(|_| unix_ms(clock));
        auth.revoke(session, occurred);
    }
    let Some(user) = event.user_id else {
        tracing::warn!(
            event = kind.subject(),
            "an event without a user was dropped"
        );
        return;
    };
    hub.publish(user, event.event_id, &stream_message);
}
