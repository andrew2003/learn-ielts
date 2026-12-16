//! The words spelling suggestions are made from, held in memory. They are read again after an
//! import.

use std::sync::Arc;

use sqlx::PgPool;
use time::OffsetDateTime;
use tokio::sync::Mutex;

use crate::dictionary::lookup::Candidate;
use crate::store::{StoreError, dictionary};

/// The words and the newest import they were read after.
type Loaded = (Option<OffsetDateTime>, Arc<Vec<Candidate>>);

#[derive(Default)]
pub struct Speller {
    loaded: Mutex<Option<Loaded>>,
}

impl Speller {
    /// The current list. One caller reads it after an import; the others wait for that read.
    pub async fn candidates(&self, pool: &PgPool) -> Result<Arc<Vec<Candidate>>, StoreError> {
        let newest = dictionary::latest_import(pool).await?;
        let mut loaded = self.loaded.lock().await;
        if let Some((read_after, words)) = loaded.as_ref()
            && *read_after == newest
        {
            return Ok(words.clone());
        }
        let words = Arc::new(dictionary::spelling_candidates(pool).await?);
        *loaded = Some((newest, words.clone()));
        Ok(words)
    }
}
