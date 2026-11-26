//! Events between services: outbox, relay to JetStream, and exactly-once handling.

mod clock;
mod consumer;
mod name;
mod outbox;
mod relay;
mod stream;

pub mod headers;

pub use clock::{Clock, IdGenerator, SystemClock, UuidV7Generator};
pub use consumer::{
    CONSUMER_ACK_WAIT, CONSUMER_MAX_DELIVER, ConsumerError, ConsumerSpec, Delivery, EventContext,
    EventHandler, EventParseError, HandlerError, MAX_DELIVERIES, Outcome, RETRY_DELAYS,
    ReceivedEvent, ensure_consumer, fetch_and_handle, handle_delivery, retry_delay, run_consumer,
};
pub use name::{EventName, EventNameError};
pub use outbox::{EnqueueError, MAX_EVENT_PAYLOAD_BYTES, NewEvent, Outbox};
pub use relay::{
    PUBLISH_ACK_TIMEOUT, PublishReport, RELAY_BACKOFF, RELAY_BATCH_SIZE, RELAY_INTERVAL, Relay,
    RelayError,
};
pub use stream::{
    STREAM_DUPLICATE_WINDOW, STREAM_MAX_AGE, STREAM_MAX_BYTES, StreamError, StreamSpec,
    ensure_stream,
};
