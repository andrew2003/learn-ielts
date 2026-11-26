use std::time::Duration;

use async_nats::jetstream::Context;
use async_nats::jetstream::stream::{Config, DiscardPolicy, RetentionPolicy, StorageType};

use crate::db::Service;

const SECONDS_PER_DAY: u64 = 24 * 60 * 60;
/// Events stay on the stream for 14 days (the upper end of the 7 to 14 day rule).
pub const STREAM_MAX_AGE: Duration = Duration::from_secs(14 * SECONDS_PER_DAY);
pub const STREAM_MAX_BYTES: i64 = 1024 * 1024 * 1024;
/// JetStream drops a repeated `Nats-Msg-Id` inside this window; the consumer dedupes beyond it.
pub const STREAM_DUPLICATE_WINDOW: Duration = Duration::from_secs(2 * 60);
const LOCAL_REPLICAS: usize = 1;

#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    #[error("cannot create or update stream {stream}: {message}")]
    Jetstream { stream: String, message: String },
}

/// One stream per service. A full stream refuses new messages (discard `new`); old ones are
/// never dropped to make room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamSpec {
    pub name: String,
    pub subjects: Vec<String>,
    pub max_age: Duration,
    pub max_bytes: i64,
    pub duplicate_window: Duration,
}

impl StreamSpec {
    pub fn new(name: &str, subjects: &[&str]) -> Self {
        Self {
            name: name.to_owned(),
            subjects: subjects
                .iter()
                .map(|subject| (*subject).to_owned())
                .collect(),
            max_age: STREAM_MAX_AGE,
            max_bytes: STREAM_MAX_BYTES,
            duplicate_window: STREAM_DUPLICATE_WINDOW,
        }
    }

    /// `IDENTITY` with subjects `identity.>`; `AI_MEDIA` with `ai-media.>`.
    pub fn for_service(service: Service) -> Self {
        let subjects = format!("{}.>", service.migrations_dir_name());
        Self::new(&service.schema().to_uppercase(), &[&subjects])
    }

    fn config(&self) -> Config {
        Config {
            name: self.name.clone(),
            subjects: self.subjects.clone(),
            retention: RetentionPolicy::Limits,
            discard: DiscardPolicy::New,
            storage: StorageType::File,
            num_replicas: LOCAL_REPLICAS,
            max_age: self.max_age,
            max_bytes: self.max_bytes,
            duplicate_window: self.duplicate_window,
            ..Config::default()
        }
    }
}

/// Creates the stream, or brings an existing one to the same settings. Running it again changes nothing.
pub async fn ensure_stream(jetstream: &Context, spec: &StreamSpec) -> Result<(), StreamError> {
    let config = spec.config();
    let failed = |message: String| StreamError::Jetstream {
        stream: spec.name.clone(),
        message,
    };
    match jetstream.get_stream(&spec.name).await {
        Ok(_) => jetstream
            .update_stream(&config)
            .await
            .map(|_| ())
            .map_err(|error| failed(error.to_string())),
        Err(_) => jetstream
            .create_stream(config)
            .await
            .map(|_| ())
            .map_err(|error| failed(error.to_string())),
    }
}
