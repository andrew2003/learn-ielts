//! An isolated JetStream stream per test. Enabled by the `nats` feature.
//!
//! Streams cannot share subjects, so every test gets its own stream name and subject root with a
//! random suffix. The stream is deleted when the value goes out of scope, also on a panic.

use uuid::Uuid;

use crate::env::{MissingEnv, nats_url};

const DELETE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Debug)]
pub struct TestStream {
    url: String,
    stream_name: String,
    subject_root: String,
}

impl TestStream {
    /// `base` is the service name the events belong to, for example `identity`.
    pub fn new(base: &str) -> Result<Self, MissingEnv> {
        let url = nats_url()?;
        let suffix = Uuid::now_v7().simple().to_string();
        let suffix = &suffix[suffix.len() - 12..];
        Ok(Self {
            url,
            stream_name: format!("T_{}_{suffix}", base.to_uppercase().replace('-', "_")),
            subject_root: format!("{base}-x{suffix}"),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn stream_name(&self) -> &str {
        &self.stream_name
    }

    /// First token of every event name of this test, for example `identity-x1a2b3c4d5e6f`.
    pub fn subject_root(&self) -> &str {
        &self.subject_root
    }

    /// An event name `<root>.<object>.<verb>.v1`.
    pub fn event_name(&self, object: &str, verb: &str) -> String {
        format!("{}.{object}.{verb}.v1", self.subject_root)
    }

    pub fn subjects(&self) -> String {
        format!("{}.>", self.subject_root)
    }
}

impl Drop for TestStream {
    fn drop(&mut self) {
        let url = self.url.clone();
        let name = self.stream_name.clone();
        let cleanup = std::thread::spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async {
                let work = async {
                    let client = async_nats::connect(&url).await.ok()?;
                    async_nats::jetstream::new(client)
                        .delete_stream(&name)
                        .await
                        .ok()
                };
                let _ = tokio::time::timeout(DELETE_TIMEOUT, work).await;
            });
        });
        let _ = cleanup.join();
    }
}
