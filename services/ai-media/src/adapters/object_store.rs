//! The shared file store (S3 or R2), read and written through one small trait, plus an in-memory
//! copy for tests. Keys are made from ids, never from a file name. Addresses and secrets are
//! never logged.
//!
//! This service reads only keys under `uploads/<user>/` and writes only under
//! `imports/<user>/<import>/`, where `<user>` is the user of the job, and under
//! `tts/<owner>/<voice>/` for speech ([`KeyRules`]).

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
use futures_util::future::BoxFuture;
use uuid::Uuid;

use crate::domain::codes::{JobCode, JobError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ObjectError {
    #[error("the object does not exist")]
    NotFound,
    #[error("the object is larger than the limit")]
    TooLarge,
    #[error("the file store cannot answer")]
    Unavailable,
}

impl ObjectError {
    pub fn job_error(self) -> JobError {
        match self {
            Self::NotFound => JobError::permanent(JobCode::InputInvalid),
            Self::TooLarge => JobError::permanent(JobCode::InputTooLarge),
            Self::Unavailable => JobError::retryable(JobCode::Internal),
        }
    }
}

pub type ObjectResult<T> = Result<T, ObjectError>;

pub trait ObjectStore: Send + Sync {
    /// The size of the object, from the store's own listing (it may lie; `get` checks again).
    fn head<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ObjectResult<u64>>;
    /// The whole object. The limit is checked while reading: an object of more than `max_bytes`
    /// is `TooLarge` after at most `max_bytes + 1` bytes were read.
    fn get<'a>(&'a self, key: &'a str, max_bytes: u64) -> BoxFuture<'a, ObjectResult<Vec<u8>>>;
    fn put<'a>(
        &'a self,
        key: &'a str,
        bytes: Vec<u8>,
        content_type: &'a str,
    ) -> BoxFuture<'a, ObjectResult<()>>;
    /// A link that reads the object without any other credential for `ttl`. It is a secret:
    /// never logged.
    fn presign_get<'a>(
        &'a self,
        key: &'a str,
        ttl: Duration,
    ) -> BoxFuture<'a, ObjectResult<String>>;
}

/// Which keys a job of one user may touch.
#[derive(Debug, Clone, Copy)]
pub struct KeyRules {
    pub user: Uuid,
}

fn plain_segments(rest: &str) -> bool {
    !rest.is_empty()
        && rest.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
}

impl KeyRules {
    /// `uploads/<user>/<something>`, with plain names only.
    pub fn may_read_upload(&self, key: &str) -> bool {
        key.strip_prefix(&format!("uploads/{}/", self.user))
            .is_some_and(plain_segments)
    }

    /// `imports/<user>/<import>/<something>`.
    pub fn may_read_import(&self, import: Uuid, key: &str) -> bool {
        key.strip_prefix(&format!("imports/{}/{}/", self.user, import))
            .is_some_and(plain_segments)
    }

    /// `tts/<owner>/<voice>/<sha>.wav` or `.mp3`: made only from ids and a hash, never from the
    /// text. `None` when a part does not have the shape of its id.
    pub fn tts_key(
        owner: Uuid,
        voice_id: &str,
        text_sha256: &str,
        content_type: &str,
    ) -> Option<String> {
        let extension = match content_type {
            "audio/wav" => "wav",
            "audio/mpeg" => "mp3",
            _ => return None,
        };
        let voice_ok = !voice_id.is_empty()
            && voice_id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
        let sha_ok = text_sha256.len() == 64 && text_sha256.chars().all(|c| c.is_ascii_hexdigit());
        (voice_ok && sha_ok).then(|| format!("tts/{owner}/{voice_id}/{text_sha256}.{extension}"))
    }

    pub fn import_prefix(&self, import: Uuid) -> String {
        format!("imports/{}/{}/", self.user, import)
    }
}

#[derive(Debug, Clone)]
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
            "ai-media-service",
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

/// An SDK error as an [`ObjectError`]. Only the error code is looked at: the SDK text can carry
/// the address of the request.
fn classify<E: ProvideErrorMetadata>(error: &E) -> ObjectError {
    match error.code() {
        Some("NoSuchKey" | "NotFound") => ObjectError::NotFound,
        _ => ObjectError::Unavailable,
    }
}

impl ObjectStore for S3Store {
    fn head<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ObjectResult<u64>> {
        Box::pin(async move {
            let out = self
                .client
                .head_object()
                .bucket(&self.bucket)
                .key(key)
                .send()
                .await
                .map_err(|e| classify(&e))?;
            u64::try_from(out.content_length().unwrap_or(0)).map_err(|_| ObjectError::Unavailable)
        })
    }

    fn get<'a>(&'a self, key: &'a str, max_bytes: u64) -> BoxFuture<'a, ObjectResult<Vec<u8>>> {
        Box::pin(async move {
            let mut out = self
                .client
                .get_object()
                .bucket(&self.bucket)
                .key(key)
                .range(format!("bytes=0-{max_bytes}"))
                .send()
                .await
                .map_err(|e| classify(&e))?;
            let mut bytes: Vec<u8> = Vec::new();
            while let Some(chunk) = out
                .body
                .try_next()
                .await
                .map_err(|_| ObjectError::Unavailable)?
            {
                let total = u64::try_from(bytes.len() + chunk.len()).unwrap_or(u64::MAX);
                if total > max_bytes {
                    return Err(ObjectError::TooLarge);
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(bytes)
        })
    }

    fn put<'a>(
        &'a self,
        key: &'a str,
        bytes: Vec<u8>,
        content_type: &'a str,
    ) -> BoxFuture<'a, ObjectResult<()>> {
        Box::pin(async move {
            self.client
                .put_object()
                .bucket(&self.bucket)
                .key(key)
                .content_type(content_type)
                .body(ByteStream::from(bytes))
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
            let config = PresigningConfig::expires_in(ttl).map_err(|_| ObjectError::Unavailable)?;
            let request = self
                .client
                .get_object()
                .bucket(&self.bucket)
                .key(key)
                .presigned(config)
                .await
                .map_err(|e| classify(&e))?;
            Ok(request.uri().to_owned())
        })
    }
}

#[derive(Default)]
struct MemoryState {
    objects: BTreeMap<String, Vec<u8>>,
    /// A size `head` reports instead of the real one.
    lies: BTreeMap<String, u64>,
    read_keys: Vec<String>,
    read_bytes: u64,
    put_keys: Vec<String>,
}

/// An in-memory store for tests; it keeps a log of what was read and written.
#[derive(Default)]
pub struct MemoryStore {
    state: Mutex<MemoryState>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, MemoryState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn insert(&self, key: &str, bytes: Vec<u8>) {
        self.lock().objects.insert(key.to_owned(), bytes);
    }

    /// Makes `head` report `size` for the key whatever it holds.
    pub fn lie_about_size(&self, key: &str, size: u64) {
        self.lock().lies.insert(key.to_owned(), size);
    }

    pub fn contents(&self, key: &str) -> Option<Vec<u8>> {
        self.lock().objects.get(key).cloned()
    }

    pub fn keys(&self) -> Vec<String> {
        self.lock().objects.keys().cloned().collect()
    }

    /// Keys of every `get` call, in order.
    pub fn reads(&self) -> Vec<String> {
        self.lock().read_keys.clone()
    }

    /// Bytes handed out by `get` calls.
    pub fn bytes_read(&self) -> u64 {
        self.lock().read_bytes
    }

    pub fn puts(&self) -> Vec<String> {
        self.lock().put_keys.clone()
    }
}

impl ObjectStore for MemoryStore {
    fn head<'a>(&'a self, key: &'a str) -> BoxFuture<'a, ObjectResult<u64>> {
        Box::pin(async move {
            let state = self.lock();
            if let Some(size) = state.lies.get(key) {
                return Ok(*size);
            }
            state
                .objects
                .get(key)
                .map(|bytes| u64::try_from(bytes.len()).unwrap_or(u64::MAX))
                .ok_or(ObjectError::NotFound)
        })
    }

    fn get<'a>(&'a self, key: &'a str, max_bytes: u64) -> BoxFuture<'a, ObjectResult<Vec<u8>>> {
        Box::pin(async move {
            let mut state = self.lock();
            state.read_keys.push(key.to_owned());
            let bytes = state
                .objects
                .get(key)
                .cloned()
                .ok_or(ObjectError::NotFound)?;
            let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
            state.read_bytes += length.min(max_bytes.saturating_add(1));
            if length > max_bytes {
                return Err(ObjectError::TooLarge);
            }
            Ok(bytes)
        })
    }

    fn put<'a>(
        &'a self,
        key: &'a str,
        bytes: Vec<u8>,
        _content_type: &'a str,
    ) -> BoxFuture<'a, ObjectResult<()>> {
        Box::pin(async move {
            let mut state = self.lock();
            state.put_keys.push(key.to_owned());
            state.objects.insert(key.to_owned(), bytes);
            Ok(())
        })
    }

    fn presign_get<'a>(
        &'a self,
        key: &'a str,
        ttl: Duration,
    ) -> BoxFuture<'a, ObjectResult<String>> {
        Box::pin(async move { Ok(format!("memory:///{key}?expires_in={}", ttl.as_secs())) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f01_r29_only_plain_keys_under_the_users_prefix_may_be_read() {
        let user = Uuid::now_v7();
        let other = Uuid::now_v7();
        let rules = KeyRules { user };
        assert!(rules.may_read_upload(&format!("uploads/{user}/abc-123")));
        for bad in [
            format!("uploads/{other}/x"),
            format!("uploads/{user}/../{other}/x"),
            format!("uploads/{user}/./x"),
            format!("uploads/{user}//x"),
            format!("uploads/{user}/"),
            format!("/uploads/{user}/x"),
            format!("uploads/{user}/x\\y"),
            format!("uploads/{user}/x y"),
            format!("imports/{user}/x"),
            String::new(),
        ] {
            assert!(!rules.may_read_upload(&bad), "{bad}");
        }
    }

    #[test]
    fn f01_r25_import_images_are_read_only_from_the_given_import() {
        let user = Uuid::now_v7();
        let import = Uuid::now_v7();
        let rules = KeyRules { user };
        let file = Uuid::now_v7();
        assert!(rules.may_read_import(import, &format!("imports/{user}/{import}/{file}/p001.jpg")));
        assert!(!rules.may_read_import(
            import,
            &format!("imports/{user}/{}/{file}/p001.jpg", Uuid::now_v7())
        ));
        assert!(!rules.may_read_import(import, &format!("uploads/{user}/{file}")));
    }

    #[tokio::test]
    async fn f01_r29_memory_store_stops_reading_past_the_limit() {
        let store = MemoryStore::new();
        store.insert("k", vec![0; 10]);
        assert_eq!(store.get("k", 10).await.map(|b| b.len()), Ok(10));
        assert_eq!(store.get("k", 9).await, Err(ObjectError::TooLarge));
        assert_eq!(store.bytes_read(), 10 + 10);
    }
}
