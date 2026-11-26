#![cfg(test)]

//! The only test of this file: it installs the global log subscriber of the process, so no
//! other test can switch the capture off.

mod support;

use std::io;
use std::sync::{Arc, Mutex};

use content::store::objects::S3Store;
use support::{Api, Caller, bytes_with_head, s3_settings, sha};
use tracing_subscriber::fmt::MakeWriter;

const MP3_HEAD: &[u8] = b"ID3\x04\x00\x00\x00\x00\x00\x00";
const SECRET: &str = "TOPSECRETKEYVALUE0123456789";

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f01_r10_logs_never_hold_presigned_urls_or_secret_keys() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let mut settings = s3_settings(SECRET);
    settings.secret_access_key = SECRET.to_owned();
    let api = Api::with_s3().await;
    let caller = Caller::new();
    let (reply, upload_id) = api
        .upload_all(caller, "a.mp3", &[bytes_with_head(MP3_HEAD, 5000)], &sha(1))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let (bad, _) = api
        .upload_all(
            caller,
            "b.mp3",
            &[bytes_with_head(b"%PDF-1", 5000)],
            &sha(2),
        )
        .await;
    assert_eq!(bad.status, 415);
    assert_eq!(api.cancel(caller, &upload_id).await.status, 204);
    let url = api
        .create_upload(caller, "c.mp3", 5000, &sha(3))
        .await
        .json()["parts"][0]["url"]
        .as_str()
        .unwrap()
        .to_owned();

    // A file store that is not there: the failure is logged, the address and key are not.
    let mut broken = settings;
    broken.endpoint = "http://127.0.0.1:1".to_owned();
    let down = Api::build(Arc::new(S3Store::new(&broken)), None, 5 * 1_048_576).await;
    let failed = down.create_upload(caller, "d.mp3", 5000, &sha(4)).await;
    assert_eq!(failed.status, 503, "{}", failed.text());

    let logs = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    assert!(!logs.is_empty(), "the capture works: something was logged");
    assert!(
        logs.contains("file store error"),
        "the failure was logged: {logs}"
    );
    for (what, value) in [
        ("signature", "X-Amz-Signature"),
        ("lower case signature", "x-amz-signature"),
        ("credential", "X-Amz-Credential"),
        ("secret key", SECRET),
        ("link", url.as_str()),
        ("authorization", "Authorization"),
        ("file name", "a.mp3"),
    ] {
        assert!(!logs.contains(value), "the logs hold the {what}");
    }
}
