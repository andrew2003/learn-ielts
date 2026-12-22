//! The real client of `identity`.

use std::sync::Arc;

use common::auth::InternalKey;
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use uuid::Uuid;

use super::{Identity, IdentityError, Profile};
use crate::http::ServiceClient;

pub struct HttpIdentity {
    client: ServiceClient,
}

impl HttpIdentity {
    pub fn new(base: &str, key: InternalKey, clock: Arc<dyn Clock>) -> Result<Self, IdentityError> {
        let client =
            ServiceClient::new(base, key, clock).map_err(|_| IdentityError::Unavailable)?;
        Ok(Self { client })
    }
}

impl Identity for HttpIdentity {
    fn profile<'a>(&'a self, user_id: Uuid) -> BoxFuture<'a, Result<Profile, IdentityError>> {
        Box::pin(async move {
            let (status, bytes) = self
                .client
                .get(&format!("/internal/v1/users/{user_id}/profile"))
                .await
                .map_err(|_| IdentityError::Unavailable)?;
            match status {
                StatusCode::OK => Profile::from_body(&bytes).ok_or(IdentityError::Unavailable),
                StatusCode::NOT_FOUND => Err(IdentityError::NotFound),
                _ => Err(IdentityError::Unavailable),
            }
        })
    }
}
