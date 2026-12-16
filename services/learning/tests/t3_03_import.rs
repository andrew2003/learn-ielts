//! Loading the dictionary files (F07-R02).

use learning::dictionary::Source;
use learning::importer::{ImportError, Summary};
use sqlx::Row;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::Db;
use crate::support::dictionary::{file_of, fixture, load, load_fixtures};
use crate::support::vocab::now;

#[derive(Debug, PartialEq)]
struct Stored {
    pos: String,
    ipa_uk: Option<String>,
    ipa_us: Option<String>,
    word_family: Vec<String>,
    cefr: Option<String>,
}

async fn entries(db: &Db, source: Source, word: &str) -> Vec<Stored> {
    sqlx::query(
        "SELECT pos, ipa_uk, ipa_us, word_family, cefr FROM dictionary_entries \
         WHERE source = $1 AND headword_key = $2 ORDER BY pos",
    )
    .bind(source.as_str())
    .bind(word)
    .fetch_all(&db.pool)
    .await
    .unwrap()
    .into_iter()
    .map(|row| Stored {
        pos: row.get("pos"),
        ipa_uk: row.get("ipa_uk"),
        ipa_us: row.get("ipa_us"),
        word_family: row.get("word_family"),
        cefr: row.get("cefr"),
    })
    .collect()
}

/// `(pos, meaning_en, meaning_vi, examples)` of a word of a source.
async fn senses(
    db: &Db,
    source: Source,
    word: &str,
) -> Vec<(String, Option<String>, Option<String>, Vec<String>)> {
    sqlx::query(
        "SELECT e.pos, s.meaning_en, s.meaning_vi, s.examples FROM dictionary_senses s \
         JOIN dictionary_entries e ON e.id = s.entry_id \
         WHERE e.source = $1 AND e.headword_key = $2 ORDER BY e.pos, s.rank",
    )
    .bind(source.as_str())
    .bind(word)
    .fetch_all(&db.pool)
    .await
    .unwrap()
    .into_iter()
    .map(|row| {
        (
            row.get("pos"),
            row.get("meaning_en"),
            row.get("meaning_vi"),
            row.get("examples"),
        )
    })
    .collect()
}

async fn sense_ids(db: &Db) -> Vec<Uuid> {
    sqlx::query_scalar("SELECT id FROM dictionary_senses ORDER BY id")
        .fetch_all(&db.pool)
        .await
        .unwrap()
}

async fn links(db: &Db) -> Vec<(String, String, String)> {
    sqlx::query("SELECT from_key, to_key, kind FROM dictionary_links ORDER BY from_key")
        .fetch_all(&db.pool)
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.get("from_key"), row.get("to_key"), row.get("kind")))
        .collect()
}

fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

#[tokio::test]
async fn f07_r02_import_reads_each_source() {
    let db = Db::new().await;
    for (source, count) in [
        (Source::EnWiktionary, 8),
        (Source::ViWiktionary, 4),
        (Source::CmuDict, 5),
        (Source::CefrJ, 6),
        (Source::Octanove, 1),
    ] {
        let summary = load(&db.pool, source, &fixture(file_of(source)), now())
            .await
            .unwrap();
        assert_eq!(
            summary,
            Summary {
                entries: count,
                skipped: 0
            },
            "{source:?}"
        );
    }

    assert_eq!(
        entries(&db, Source::EnWiktionary, "curator").await,
        [Stored {
            pos: "noun".to_owned(),
            ipa_uk: text("kj\u{28a}\u{259}\u{2c8}re\u{26a}t\u{259}"),
            ipa_us: text("\u{2c8}kj\u{28a}re\u{26a}t\u{259}r"),
            word_family: vec!["curate".to_owned(), "curation".to_owned()],
            cefr: None,
        }]
    );
    let curator = senses(&db, Source::EnWiktionary, "curator").await;
    assert_eq!(curator.len(), 1);
    assert_eq!(
        curator[0].1,
        text("A person who looks after a museum collection.")
    );
    assert!(curator[0].2.is_some(), "the Vietnamese translation");
    assert_eq!(curator[0].3, ["The curator opened the new gallery."]);

    // The word-level translation of the noun is a sense of its own, without English.
    let study = senses(&db, Source::EnWiktionary, "study").await;
    assert_eq!(study.len(), 3);
    assert_eq!(study[0].1, text("The act of learning."));
    assert!(study[1].1.is_none() && study[1].2.is_some());
    assert_eq!(study[2].1, text("To spend time learning a subject."));

    // An untagged sound belongs to no variety.
    let park = entries(&db, Source::EnWiktionary, "car park").await;
    assert_eq!((&park[0].ipa_uk, &park[0].ipa_us), (&None, &None));

    let cat = entries(&db, Source::CmuDict, "cat").await;
    assert_eq!(cat[0].ipa_us, text("k\u{e6}t"));
    assert_eq!(senses(&db, Source::ViWiktionary, "cat").await.len(), 1);
    assert_eq!(
        entries(&db, Source::CefrJ, "analyze").await[0].cefr,
        text("B1")
    );
    assert_eq!(
        entries(&db, Source::Octanove, "curator").await[0].cefr,
        text("C1")
    );

    // Names, misspellings and old spellings are not there; forms and spellings are links.
    for gone in ["london", "recieve", "shew", "analyse", "studies", "chat"] {
        assert_eq!(entries(&db, Source::EnWiktionary, gone).await, [], "{gone}");
    }
    let link = |from: &str, to: &str, kind: &str| (from.into(), to.into(), kind.into());
    assert_eq!(
        links(&db).await,
        [
            link("analyse", "analyze", "alt"),
            link("studies", "study", "form")
        ]
    );
    assert_eq!(
        db.count("SELECT count(*) FROM dictionary_sources WHERE entries > 0")
            .await,
        5
    );
}

#[tokio::test]
async fn f07_r02_import_skips_bad_lines() {
    let db = Db::new().await;
    let good = |word: &str| {
        format!(
            "{{\"word\": \"{word}\", \"pos\": \"noun\", \"lang_code\": \"en\", \
             \"senses\": [{{\"glosses\": [\"x\"]}}]}}\n"
        )
    };
    let mut file = good("first").into_bytes();
    file.extend_from_slice(b"{\"word\": \n");
    file.extend_from_slice(b"{\"word\": \"a\", \"lang_code\": \"en\", \"senses\": 5}\n");
    // Valid JSON, but longer than a line may be.
    file.extend_from_slice(good(&"w".repeat(4 * 1024 * 1024)).as_bytes());
    file.extend_from_slice(b"\xff\xfe\n");
    // The database takes no NUL character.
    file.extend_from_slice(good("a\\u0000b").as_bytes());
    file.extend_from_slice(good("last").trim_end().as_bytes());

    let summary = load(&db.pool, Source::EnWiktionary, &file, now())
        .await
        .unwrap();

    assert_eq!(
        summary,
        Summary {
            entries: 2,
            skipped: 5
        }
    );
    assert_eq!(db.count("SELECT count(*) FROM dictionary_senses").await, 2);
    assert_eq!(db.count("SELECT skipped FROM dictionary_sources").await, 5);
}

#[tokio::test]
async fn f07_r02_reimport_replaces_and_keeps_sense_ids() {
    let db = Db::new().await;
    let first = now();
    load_fixtures(&db.pool, first).await;
    let count = |db: &Db| {
        let pool = db.pool.clone();
        async move {
            let row = sqlx::query(
                "SELECT (SELECT count(*) FROM dictionary_entries) AS entries, \
                 (SELECT count(*) FROM dictionary_senses) AS senses, \
                 (SELECT count(*) FROM dictionary_links) AS links, \
                 (SELECT count(*) FROM dictionary_vi_terms) AS terms, \
                 (SELECT max(imported_at) FROM dictionary_sources) AS imported",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            (
                row.get::<i64, _>("entries"),
                row.get::<i64, _>("senses"),
                row.get::<i64, _>("links"),
                row.get::<i64, _>("terms"),
                row.get::<OffsetDateTime, _>("imported"),
            )
        }
    };
    let before = count(&db).await;
    let ids = sense_ids(&db).await;

    let later = first + Duration::seconds(10);
    load_fixtures(&db.pool, later).await;
    let after = count(&db).await;
    assert_eq!(
        (after.0, after.1, after.2, after.3),
        (before.0, before.1, before.2, before.3)
    );
    assert_eq!(after.4, later);
    assert_eq!(sense_ids(&db).await, ids);

    // An empty file, and a file of another source: nothing changes.
    for wrong in [Vec::new(), fixture("cmudict.dict"), fixture("cefr-j.csv")] {
        let refused = load(
            &db.pool,
            Source::EnWiktionary,
            &wrong,
            later + Duration::seconds(10),
        )
        .await;
        assert!(matches!(refused, Err(ImportError::NoEntry { .. })));
        assert_eq!(count(&db).await, after);
    }
    let refused = load(
        &db.pool,
        Source::CefrJ,
        &fixture("enwiktionary.jsonl"),
        later,
    )
    .await;
    assert!(matches!(refused, Err(ImportError::NoEntry { .. })));
    assert_eq!(count(&db).await, after);
}
