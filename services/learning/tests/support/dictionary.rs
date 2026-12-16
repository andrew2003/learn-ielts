// Each test file uses a different part of these helpers.
#![allow(dead_code)]

use common::events::UuidV7Generator;
use learning::dictionary::Source;
use learning::importer::{self, ImportError, Summary};
use sqlx::PgPool;
use time::OffsetDateTime;

/// A file of `tests/fixtures/dictionary`, all written for the tests.
pub fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../tests/fixtures/dictionary/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).unwrap()
}

pub fn file_of(source: Source) -> &'static str {
    match source {
        Source::EnWiktionary => "enwiktionary.jsonl",
        Source::ViWiktionary => "viwiktionary.jsonl",
        Source::CmuDict => "cmudict.dict",
        Source::CefrJ => "cefr-j.csv",
        Source::Octanove => "octanove.csv",
    }
}

pub async fn load(
    pool: &PgPool,
    source: Source,
    content: &[u8],
    now: OffsetDateTime,
) -> Result<Summary, ImportError> {
    importer::import(pool, source, content, now, &UuidV7Generator).await
}

/// All five fixtures.
pub async fn load_fixtures(pool: &PgPool, now: OffsetDateTime) {
    for source in Source::ALL {
        load(pool, source, &fixture(file_of(source)), now)
            .await
            .unwrap();
    }
}
