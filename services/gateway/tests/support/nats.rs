//! Publishing events like the other services do, on subjects only this test listens to.

use std::sync::Arc;

use common::events::Clock;
use serde_json::Value;
use test_support::env::nats_url;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::ManualClock;

pub struct Broker {
    pub url: String,
    pub prefix: String,
    client: async_nats::Client,
    clock: Arc<ManualClock>,
}

impl Broker {
    pub async fn connect(url: &str, prefix: &str, clock: Arc<ManualClock>) -> Self {
        let client = async_nats::connect(url).await.unwrap();
        Self {
            url: url.to_owned(),
            prefix: prefix.to_owned(),
            client,
            clock,
        }
    }

    /// Where this test's events go: the broker of the slot and a subject prefix of its own.
    pub fn new_prefix() -> (String, String) {
        let suffix = Uuid::now_v7().simple().to_string();
        (
            nats_url().unwrap(),
            format!("gt{}", &suffix[suffix.len() - 12..]),
        )
    }

    pub async fn publish(
        &self,
        subject: &str,
        user: Option<Uuid>,
        event_id: Uuid,
        payload: &Value,
    ) {
        let at = self.clock.now();
        self.publish_at(subject, user, event_id, at, payload).await;
    }

    pub async fn publish_at(
        &self,
        subject: &str,
        user: Option<Uuid>,
        event_id: Uuid,
        at: OffsetDateTime,
        payload: &Value,
    ) {
        let mut headers = async_nats::HeaderMap::new();
        headers.insert("Event-Id", event_id.to_string());
        headers.insert("Occurred-At", at.format(&Rfc3339).unwrap());
        headers.insert("Schema-Version", "1");
        headers.insert("Trace-Id", Uuid::now_v7().to_string());
        if let Some(user) = user {
            headers.insert("User-Id", user.to_string());
        }
        self.client
            .publish_with_headers(
                format!("{}.{subject}", self.prefix),
                headers,
                payload.to_string().into(),
            )
            .await
            .unwrap();
        self.client.flush().await.unwrap();
    }
}
