//! The file store (S3 or R2) behind one trait, plus an in-memory copy for tests.
//!
//! Object keys are made from ids (`uploads/<owner>/<upload>`), never from a file name. Presigned
//! addresses and secrets are never logged.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use aws_sdk_s3::Client;
use aws_sdk_s3::config::{
    BehaviorVersion, Credentials, Region, RequestChecksumCalculation, ResponseChecksumValidation,
};
use aws_sdk_s3::error::ProvideErrorMetadata;
use aws_sdk_s3::presigning::PresigningConfig;
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::types::{CompletedMultipartUpload, CompletedPart};
use futures_util::future::BoxFuture;

pub use crate::domain::parts::PartInfo;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ObjectError {
    #[error("the multipart upload does not exist")]
    NoSuchUpload,
    #[error("the object does not exist")]
    NoSuchKey,
    #[error("the file store cannot answer: {0}")]
    Unavailable(String),
}

pub type ObjectResult<T> = Result<T, ObjectError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DonePart {
    pub n: i32,
    pub etag: String,
}

/// What the service needs from the file store. Methods return boxed futures so the store can
/// be used as `Arc<dyn ObjectStore>`.
pub trait ObjectStore: Send + Sync {
    fn create_multipart<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ObjectResult<String>>;
    fn presign_part<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
        n: i32,
        ttl: Duration,
    ) -> BoxFuture<'a, ObjectResult<String>>;
    fn list_parts<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
    ) -> BoxFuture<'a, ObjectResult<Vec<PartInfo>>>;
    fn complete_multipart<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
        parts: &'a [DonePart],
    ) -> BoxFuture<'a, ObjectResult<()>>;
    fn abort_multipart<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
    ) -> BoxFuture<'a, ObjectResult<()>>;
    fn read_head<'a>(&'a self, key: &'a str, len: usize) -> BoxFuture<'a, ObjectResult<Vec<u8>>>;
    /// Writes a whole object in one request. Only for files that are already on this machine.
    fn put_object<'a>(&'a self, key: &'a str, bytes: Vec<u8>) -> BoxFuture<'a, ObjectResult<()>>;
    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ObjectResult<()>>;
    fn presign_get<'a>(
        &'a self,
        key: &'a str,
        ttl: Duration,
    ) -> BoxFuture<'a, ObjectResult<String>>;
    /// Cheap check that the store answers (for `/ready`).
    fn ping(&self) -> BoxFuture<'_, ObjectResult<()>>;
}

pub struct S3Settings {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub access_key_id: String,
    pub secret_access_key: String,
}

/// The real store, through the AWS SDK. Path-style addresses, so a local mock and R2 both work.
pub struct S3Store {
    client: Client,
    bucket: String,
}

impl S3Store {
    pub fn new(settings: &S3Settings) -> Self {
        let credentials = Credentials::new(
            &settings.access_key_id,
            &settings.secret_access_key,
            None,
            None,
            "content-service",
        );
        let config = aws_sdk_s3::Config::builder()
            .behavior_version(BehaviorVersion::latest())
            .region(Region::new(settings.region.clone()))
            .endpoint_url(&settings.endpoint)
            .credentials_provider(credentials)
            .force_path_style(true)
            .request_checksum_calculation(RequestChecksumCalculation::WhenRequired)
            .response_checksum_validation(ResponseChecksumValidation::WhenRequired)
            .build();
        Self {
            client: Client::from_conf(config),
            bucket: settings.bucket.clone(),
        }
    }
}

/// An SDK error as an [`ObjectError`]. Only the error code is kept: the SDK text can carry the
/// address of the request.
fn classify<E: ProvideErrorMetadata>(error: &E) -> ObjectError {
    match error.code() {
        Some("NoSuchUpload") => ObjectError::NoSuchUpload,
        Some("NoSuchKey") => ObjectError::NoSuchKey,
        Some(code) => ObjectError::Unavailable(code.to_owned()),
        None => ObjectError::Unavailable("no answer".to_owned()),
    }
}

fn presigning(ttl: Duration) -> ObjectResult<PresigningConfig> {
    PresigningConfig::expires_in(ttl)
        .map_err(|_| ObjectError::Unavailable("bad link lifetime".to_owned()))
}

impl ObjectStore for S3Store {
    fn create_multipart<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ObjectResult<String>> {
        Box::pin(async move {
            let out = self
                .client
                .create_multipart_upload()
                .bucket(&self.bucket)
                .key(key)
                .send()
                .await
                .map_err(|e| classify(&e))?;
            out.upload_id()
                .map(str::to_owned)
                .ok_or_else(|| ObjectError::Unavailable("no upload id".to_owned()))
        })
    }

    fn presign_part<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
        n: i32,
        ttl: Duration,
    ) -> BoxFuture<'a, ObjectResult<String>> {
        Box::pin(async move {
            let request = self
                .client
                .upload_part()
                .bucket(&self.bucket)
                .key(key)
                .upload_id(upload_id)
                .part_number(n)
                .presigned(presigning(ttl)?)
                .await
                .map_err(|e| classify(&e))?;
            Ok(request.uri().to_owned())
        })
    }

    fn list_parts<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
    ) -> BoxFuture<'a, ObjectResult<Vec<PartInfo>>> {
        Box::pin(async move {
            let mut parts = Vec::new();
            let mut marker: Option<String> = None;
            loop {
                let out = self
                    .client
                    .list_parts()
                    .bucket(&self.bucket)
                    .key(key)
                    .upload_id(upload_id)
                    .set_part_number_marker(marker.clone())
                    .send()
                    .await
                    .map_err(|e| classify(&e))?;
                for part in out.parts() {
                    if let (Some(n), Some(etag)) = (part.part_number(), part.e_tag()) {
                        parts.push(PartInfo {
                            n,
                            etag: etag.to_owned(),
                            size: u64::try_from(part.size().unwrap_or(0)).unwrap_or(0),
                        });
                    }
                }
                match (out.is_truncated(), out.next_part_number_marker()) {
                    (Some(true), Some(next)) => marker = Some(next.to_owned()),
                    _ => break,
                }
            }
            Ok(parts)
        })
    }

    fn complete_multipart<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
        parts: &'a [DonePart],
    ) -> BoxFuture<'a, ObjectResult<()>> {
        Box::pin(async move {
            let done: Vec<CompletedPart> = parts
                .iter()
                .map(|part| {
                    CompletedPart::builder()
                        .part_number(part.n)
                        .e_tag(&part.etag)
                        .build()
                })
                .collect();
            self.client
                .complete_multipart_upload()
                .bucket(&self.bucket)
                .key(key)
                .upload_id(upload_id)
                .multipart_upload(
                    CompletedMultipartUpload::builder()
                        .set_parts(Some(done))
                        .build(),
                )
                .send()
                .await
                .map_err(|e| classify(&e))?;
            Ok(())
        })
    }

    fn abort_multipart<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
    ) -> BoxFuture<'a, ObjectResult<()>> {
        Box::pin(async move {
            self.client
                .abort_multipart_upload()
                .bucket(&self.bucket)
                .key(key)
                .upload_id(upload_id)
                .send()
                .await
                .map_err(|e| classify(&e))?;
            Ok(())
        })
    }

    fn read_head<'a>(&'a self, key: &'a str, len: usize) -> BoxFuture<'a, ObjectResult<Vec<u8>>> {
        Box::pin(async move {
            let last = len.saturating_sub(1);
            let out = self
                .client
                .get_object()
                .bucket(&self.bucket)
                .key(key)
                .range(format!("bytes=0-{last}"))
                .send()
                .await
                .map_err(|e| classify(&e))?;
            let bytes = out
                .body
                .collect()
                .await
                .map_err(|_| ObjectError::Unavailable("read failed".to_owned()))?;
            Ok(bytes.into_bytes().to_vec())
        })
    }

    fn put_object<'a>(&'a self, key: &'a str, bytes: Vec<u8>) -> BoxFuture<'a, ObjectResult<()>> {
        Box::pin(async move {
            self.client
                .put_object()
                .bucket(&self.bucket)
                .key(key)
                .body(ByteStream::from(bytes))
                .send()
                .await
                .map_err(|e| classify(&e))?;
            Ok(())
        })
    }

    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ObjectResult<()>> {
        Box::pin(async move {
            self.client
                .delete_object()
                .bucket(&self.bucket)
                .key(key)
                .send()
                .await
                .map_err(|e| classify(&e))?;
            Ok(())
        })
    }

    fn presign_get<'a>(
        &'a self,
        key: &'a str,
        ttl: Duration,
    ) -> BoxFuture<'a, ObjectResult<String>> {
        Box::pin(async move {
            let request = self
                .client
                .get_object()
                .bucket(&self.bucket)
                .key(key)
                .presigned(presigning(ttl)?)
                .await
                .map_err(|e| classify(&e))?;
            Ok(request.uri().to_owned())
        })
    }

    fn ping(&self) -> BoxFuture<'_, ObjectResult<()>> {
        Box::pin(async move {
            self.client
                .head_bucket()
                .bucket(&self.bucket)
                .send()
                .await
                .map_err(|e| classify(&e))?;
            Ok(())
        })
    }
}

#[derive(Default)]
struct MemoryState {
    next_id: u64,
    /// `(key, upload_id)` to the parts put so far.
    multiparts: BTreeMap<(String, String), BTreeMap<i32, Vec<u8>>>,
    objects: BTreeMap<String, Vec<u8>>,
    /// Keys of `create_multipart` calls, in order.
    created: Vec<String>,
    /// Keys of `presign_get` calls, in order.
    linked: Vec<String>,
}

/// A file store in memory, for tests that do not need a real one. A "link" is
/// `memory://<upload id>/<key>/<n>`; `put_part` plays the browser.
#[derive(Default)]
pub struct MemoryStore {
    state: Mutex<MemoryState>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn with<T>(&self, action: impl FnOnce(&mut MemoryState) -> T) -> T {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        action(&mut guard)
    }

    /// Puts one part through a link made by `presign_part` and returns its ETag.
    pub fn put_part(&self, url: &str, bytes: &[u8]) -> Result<String, ObjectError> {
        let rest = url
            .strip_prefix("memory://")
            .ok_or_else(|| ObjectError::Unavailable("not a memory link".to_owned()))?;
        let mut pieces = rest.splitn(3, '/');
        let (upload_id, key_and_n) = (pieces.next(), pieces.next().zip(pieces.next()));
        let (Some(upload_id), Some((key_head, tail))) = (upload_id, key_and_n) else {
            return Err(ObjectError::NoSuchUpload);
        };
        let (key_tail, number) = tail
            .rsplit_once('/')
            .ok_or_else(|| ObjectError::Unavailable("bad link".to_owned()))?;
        let key = format!("{key_head}/{key_tail}");
        let n: i32 = number
            .parse()
            .map_err(|_| ObjectError::Unavailable("bad link".to_owned()))?;
        self.with(|state| {
            let parts = state
                .multiparts
                .get_mut(&(key, upload_id.to_owned()))
                .ok_or(ObjectError::NoSuchUpload)?;
            parts.insert(n, bytes.to_vec());
            Ok(format!("etag-{n}-{}", bytes.len()))
        })
    }

    pub fn open_multiparts(&self) -> usize {
        self.with(|state| state.multiparts.len())
    }

    pub fn created_keys(&self) -> Vec<String> {
        self.with(|state| state.created.clone())
    }

    /// Keys of the read links made so far.
    pub fn linked_keys(&self) -> Vec<String> {
        self.with(|state| state.linked.clone())
    }

    pub fn has_object(&self, key: &str) -> bool {
        self.with(|state| state.objects.contains_key(key))
    }
}

impl ObjectStore for MemoryStore {
    fn create_multipart<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ObjectResult<String>> {
        Box::pin(async move {
            Ok(self.with(|state| {
                state.next_id += 1;
                let id = format!("mp{}", state.next_id);
                state
                    .multiparts
                    .insert((key.to_owned(), id.clone()), BTreeMap::new());
                state.created.push(key.to_owned());
                id
            }))
        })
    }

    fn presign_part<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
        n: i32,
        _ttl: Duration,
    ) -> BoxFuture<'a, ObjectResult<String>> {
        Box::pin(async move { Ok(format!("memory://{upload_id}/{key}/{n}")) })
    }

    fn list_parts<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
    ) -> BoxFuture<'a, ObjectResult<Vec<PartInfo>>> {
        Box::pin(async move {
            self.with(|state| {
                let parts = state
                    .multiparts
                    .get(&(key.to_owned(), upload_id.to_owned()))
                    .ok_or(ObjectError::NoSuchUpload)?;
                Ok(parts
                    .iter()
                    .map(|(n, bytes)| PartInfo {
                        n: *n,
                        etag: format!("\"etag-{n}-{}\"", bytes.len()),
                        size: bytes.len() as u64,
                    })
                    .collect())
            })
        })
    }

    fn complete_multipart<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
        parts: &'a [DonePart],
    ) -> BoxFuture<'a, ObjectResult<()>> {
        Box::pin(async move {
            self.with(|state| {
                let stored = state
                    .multiparts
                    .remove(&(key.to_owned(), upload_id.to_owned()))
                    .ok_or(ObjectError::NoSuchUpload)?;
                let mut whole = Vec::new();
                for part in parts {
                    whole.extend_from_slice(stored.get(&part.n).ok_or_else(|| {
                        ObjectError::Unavailable("a part is not there".to_owned())
                    })?);
                }
                state.objects.insert(key.to_owned(), whole);
                Ok(())
            })
        })
    }

    fn abort_multipart<'a>(
        &'a self,
        key: &'a str,
        upload_id: &'a str,
    ) -> BoxFuture<'a, ObjectResult<()>> {
        Box::pin(async move {
            self.with(|state| {
                state
                    .multiparts
                    .remove(&(key.to_owned(), upload_id.to_owned()))
                    .map(|_| ())
                    .ok_or(ObjectError::NoSuchUpload)
            })
        })
    }

    fn read_head<'a>(&'a self, key: &'a str, len: usize) -> BoxFuture<'a, ObjectResult<Vec<u8>>> {
        Box::pin(async move {
            self.with(|state| {
                state
                    .objects
                    .get(key)
                    .map(|bytes| bytes.iter().take(len).copied().collect())
                    .ok_or(ObjectError::NoSuchKey)
            })
        })
    }

    fn put_object<'a>(&'a self, key: &'a str, bytes: Vec<u8>) -> BoxFuture<'a, ObjectResult<()>> {
        Box::pin(async move {
            self.with(|state| state.objects.insert(key.to_owned(), bytes));
            Ok(())
        })
    }

    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ObjectResult<()>> {
        Box::pin(async move {
            self.with(|state| state.objects.remove(key));
            Ok(())
        })
    }

    fn presign_get<'a>(
        &'a self,
        key: &'a str,
        _ttl: Duration,
    ) -> BoxFuture<'a, ObjectResult<String>> {
        Box::pin(async move {
            self.with(|state| state.linked.push(key.to_owned()));
            Ok(format!("memory://get/{key}"))
        })
    }

    fn ping(&self) -> BoxFuture<'_, ObjectResult<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn memory_store_puts_lists_completes_and_reads_the_head() {
        let store = MemoryStore::new();
        let key = "uploads/o/u";
        let id = store.create_multipart(key).await.unwrap();
        let first = store
            .presign_part(key, &id, 1, Duration::from_secs(1))
            .await
            .unwrap();
        let second = store
            .presign_part(key, &id, 2, Duration::from_secs(1))
            .await
            .unwrap();
        let e1 = store.put_part(&first, b"%PDF-abc").unwrap();
        let e2 = store.put_part(&second, b"tail").unwrap();
        let listed = store.list_parts(key, &id).await.unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].etag.trim_matches('"'), e1);
        let parts = [DonePart { n: 1, etag: e1 }, DonePart { n: 2, etag: e2 }];
        store.complete_multipart(key, &id, &parts).await.unwrap();
        assert_eq!(store.read_head(key, 5).await.unwrap(), b"%PDF-");
        assert_eq!(
            store.list_parts(key, &id).await,
            Err(ObjectError::NoSuchUpload)
        );
        store.delete(key).await.unwrap();
        assert_eq!(store.read_head(key, 5).await, Err(ObjectError::NoSuchKey));
    }
}
