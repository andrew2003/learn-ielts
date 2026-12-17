//! Import of a word list: preview, then save (F07-R01).

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::cards::{CARDS, api, deck, key, make, post, refused, word};
use crate::support::collocations::{add, verb_noun};
use crate::support::xlsx::{base64, inline, workbook, workbook_without_sheets, zip};
use crate::support::{Api, Reply};

const IMPORTS: &str = "/api/v1/cards/imports";

async fn preview(api: &Api, user: Uuid, body: &Value) -> Reply {
    post(api, user, IMPORTS, body).await
}

async fn pasted(api: &Api, user: Uuid, text: &str) -> Value {
    let reply = preview(api, user, &json!({"kind": "paste", "text": text})).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    reply.json()
}

fn commit_path(preview: &Value) -> String {
    format!(
        "{IMPORTS}/{}/commit",
        preview["import_id"].as_str().unwrap()
    )
}

async fn commit(api: &Api, user: Uuid, preview: &Value, body: &Value) -> Reply {
    post(api, user, &commit_path(preview), body).await
}

/// The rows as `(headword, meaning, status, code)`; `n` counts from 1.
fn rows(preview: &Value) -> Vec<(String, String, String, String)> {
    let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
    preview["rows"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(index, row)| {
            assert_eq!(row["n"], json!(index + 1));
            (
                text(&row["headword"]),
                text(&row["meaning_vi"]),
                text(&row["status"]),
                text(&row["code"]),
            )
        })
        .collect()
}

fn row(
    headword: &str,
    meaning: &str,
    status: &str,
    code: &str,
) -> (String, String, String, String) {
    (
        headword.to_owned(),
        meaning.to_owned(),
        status.to_owned(),
        code.to_owned(),
    )
}

fn new_row(headword: &str, meaning: &str) -> (String, String, String, String) {
    row(headword, meaning, "new", "-")
}

#[tokio::test]
async fn f07_r01_import_reads_paste_csv_xlsx() {
    let api = api().await;
    let user = Uuid::now_v7();
    // The header of a Vietnamese list, in capitals.
    let text = "T\u{1eea} V\u{1ef0}NG\tNGH\u{128}A\n\
        one\tfirst\tignored\n\
        \n\
        two - second - still the second\n\
        three \u{2013} third\n\
        four = fourth\n\
        five: fifth\n\
        well-known\n\
        \x20  six  \n\
        seven - a: b\n\
        eight\u{2013}nine\n";
    let result = pasted(&api, user, text).await;
    assert_eq!(
        rows(&result),
        [
            new_row("one", "first"),
            new_row("two", "second - still the second"),
            new_row("three", "third"),
            new_row("four", "fourth"),
            new_row("five", "fifth"),
            new_row("well-known", "-"),
            new_row("six", "-"),
            new_row("seven", "a: b"),
            new_row("eight\u{2013}nine", "-"),
        ]
    );
    assert_eq!(
        (
            &result["new_count"],
            &result["dup_count"],
            &result["error_count"]
        ),
        (&json!(9), &json!(0), &json!(0))
    );
    assert!(result["expires_at"].is_string());

    for (text, header_and_rows) in [
        (
            "\u{feff}word,meaning,extra\none,\"first, and more\",x\n,,\n\ntwo\n",
            vec![new_row("one", "first, and more"), new_row("two", "-")],
        ),
        (
            "Term;Meaning\nthree;third, and more\n",
            vec![new_row("three", "third, and more")],
        ),
        (
            "four\tfourth; and more\n",
            vec![new_row("four", "fourth; and more")],
        ),
        (
            "\"five, or so\";fifth\n",
            vec![new_row("five, or so", "fifth")],
        ),
    ] {
        let reply = preview(&api, user, &json!({"kind": "csv", "text": text})).await;
        assert_eq!(reply.status, 201, "{}", reply.text());
        assert_eq!(rows(&reply.json()), header_and_rows, "{text:?}");
    }

    let sheet = [
        format!(
            "<row r=\"1\">{}{}</row>",
            inline("A1", "Headword"),
            inline("B1", "Meaning")
        ),
        format!(
            "<row r=\"2\">{}{}{}</row>",
            "<c r=\"A2\" t=\"s\"><v>0</v></c>",
            inline("B2", "  first  "),
            inline("C2", "ignored"),
        ),
        "<row r=\"3\"/>".to_owned(),
        format!("<row r=\"4\">{}</row>", "<c r=\"A4\"><v>1984</v></c>"),
        format!("<row r=\"5\">{}</row>", inline("B5", "no word")),
        format!("<row r=\"9\">{}</row>", inline("A9", "last")),
    ]
    .concat();
    let data = base64(&workbook(&sheet, &["shared"]));
    let reply = preview(&api, user, &json!({"kind": "xlsx", "data_base64": data})).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    assert_eq!(
        rows(&reply.json()),
        [
            new_row("shared", "first"),
            new_row("1984", "-"),
            row("-", "no word", "error", "EMPTY_WORD"),
            new_row("last", "-"),
        ]
    );
}

#[tokio::test]
async fn f07_r01_a_saved_collocation_is_not_a_saved_word() {
    let api = api().await;
    let user = Uuid::now_v7();
    let phrase = add(&api, user, verb_noun("make progress")).await;
    let meaning = phrase["meaning"]["vi"].as_str().unwrap().to_owned();

    let same = pasted(&api, user, &format!("make progress - {meaning}")).await;
    assert_eq!(rows(&same), [new_row("make progress", &meaning)]);
    let bare = pasted(&api, user, "Make Progress").await;
    assert_eq!(rows(&bare), [new_row("Make Progress", "-")]);
}

#[tokio::test]
async fn f07_r01_import_reports_bad_and_duplicate_rows() {
    let api = api().await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    make(
        &api,
        user,
        json!({"headword": "curator", "meaning_vi": "Keeper"}),
    )
    .await;
    word(&api, user, "receive").await;
    word(&api, other, "cat").await;

    let long_word = "w".repeat(101);
    let long_meaning = "m".repeat(501);
    let text = format!(
        " - orphan\n{long_word}\nok - {long_meaning}\na\u{1}b\n\
         Curator -  keeper \ncurator - another\nreceive\ncat - x\nCAT - X\ncat\n"
    );
    let result = pasted(&api, user, &text).await;
    let found = rows(&result);
    assert_eq!(found[0], row("-", "orphan", "error", "EMPTY_WORD"));
    assert_eq!(
        (found[1].2.as_str(), found[1].3.as_str()),
        ("error", "WORD_TOO_LONG")
    );
    assert!(found[1].0.chars().count() <= 100, "only a part is kept");
    assert_eq!(
        (found[2].2.as_str(), found[2].3.as_str()),
        ("error", "MEANING_TOO_LONG")
    );
    assert_eq!(found[3], row("ab", "-", "error", "INVALID_CHARS"));
    assert_eq!(
        found[4..],
        [
            row("Curator", "keeper", "dup", "ALREADY_SAVED"),
            new_row("curator", "another"),
            row("receive", "-", "dup", "ALREADY_SAVED"),
            new_row("cat", "x"),
            row("CAT", "X", "dup", "DUPLICATE_IN_LIST"),
            row("cat", "-", "dup", "DUPLICATE_IN_LIST"),
        ]
    );
    assert_eq!(
        (
            &result["new_count"],
            &result["dup_count"],
            &result["error_count"]
        ),
        (&json!(2), &json!(4), &json!(4))
    );

    let thousand: String = (0..1000).map(|number| format!("word {number}\n")).collect();
    let result = pasted(&api, user, &format!("word\n{thousand}")).await;
    assert_eq!(result["new_count"], 1000);
    let too_many = format!("{thousand}one more\n");
    let sheet: String = (1..=1001)
        .map(|number| format!("<row r=\"{number}\"><c r=\"A{number}\"><v>{number}</v></c></row>"))
        .collect();
    for body in [
        json!({"kind": "paste", "text": too_many}),
        json!({"kind": "csv", "text": too_many}),
        json!({"kind": "xlsx", "data_base64": base64(&workbook(&sheet, &[]))}),
    ] {
        let reply = preview(&api, user, &body).await;
        assert_eq!(
            (reply.status, reply.code()),
            (422, "TOO_MANY_ROWS".to_owned())
        );
    }
}

#[tokio::test]
async fn f07_r01_a_hostile_file_is_refused() {
    let api = api().await;
    let user = Uuid::now_v7();
    let bomb = vec![b' '; 21 * 1024 * 1024];
    let formula = "<row r=\"1\"><c r=\"A1\"><f>1+1</f></c></row>";
    let far = format!("<row r=\"1048576\">{}</row>", inline("XFD1048576", "far"));
    let far_shared = "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>4000000000</v></c></row>";
    let files: [(&str, String); 9] = [
        ("not base64", "not base64!!".to_owned()),
        ("not a zip", base64(b"hello")),
        ("an empty zip", base64(&zip(&[]))),
        ("no workbook", base64(&zip(&[("a.txt", b"a")]))),
        ("no sheet", base64(&workbook_without_sheets())),
        ("only a formula", base64(&workbook(formula, &[]))),
        ("a cell far away", base64(&workbook(&far, &[]))),
        ("a missing string", base64(&workbook(far_shared, &[]))),
        (
            "a bomb",
            base64(&zip(&[("xl/worksheets/sheet1.xml", &bomb)])),
        ),
    ];
    for (what, data) in files {
        let started = Instant::now();
        let reply = preview(&api, user, &json!({"kind": "xlsx", "data_base64": data})).await;
        assert_eq!(
            (reply.status, reply.code()),
            (422, "BAD_FILE".to_owned()),
            "{what}: {}",
            reply.text()
        );
        assert!(started.elapsed() < Duration::from_secs(20), "{what}");
    }

    for body in [
        json!({"kind": "paste", "text": "a".repeat(300_001)}),
        json!({"kind": "csv", "text": "a".repeat(300_001)}),
        json!({"kind": "xlsx", "data_base64": "a".repeat(900_001)}),
        json!({"kind": "paste", "text": "a".repeat(1_100_000)}),
    ] {
        let reply = preview(&api, user, &body).await;
        assert_eq!((reply.status, reply.code()), (413, "TOO_LARGE".to_owned()));
    }

    for (body, field, code) in [
        (json!({"text": "a"}), "kind", "REQUIRED"),
        (json!({"kind": "pdf", "text": "a"}), "kind", "INVALID"),
        (json!({"kind": "paste"}), "text", "REQUIRED"),
        (json!({"kind": "paste", "text": ""}), "text", "INVALID"),
        (json!({"kind": "xlsx"}), "data_base64", "REQUIRED"),
        (
            json!({"kind": "paste", "text": "a", "data_base64": "YQ=="}),
            "data_base64",
            "UNKNOWN_FIELD",
        ),
        (
            json!({"kind": "xlsx", "data_base64": "YQ==", "text": "a"}),
            "text",
            "UNKNOWN_FIELD",
        ),
    ] {
        refused(&preview(&api, user, &body).await, field, code);
    }
    assert_eq!(api.db.count("SELECT count(*) FROM card_imports").await, 0);
}

#[tokio::test]
async fn f07_r01_a_preview_is_saved_once() {
    let api = api().await;
    let (user, other) = (Uuid::now_v7(), Uuid::now_v7());
    word(&api, user, "study").await;
    let list = deck(&api, Some(user)).await;
    let result = pasted(
        &api,
        user,
        "curator\nreceive - mine\nbad\u{1}\nzzyzzq\nstudy\ncar park - x\n",
    )
    .await;
    assert_eq!(result["new_count"], 4);
    // Saved by hand between the preview and the commit: merged, not twice.
    make(
        &api,
        user,
        json!({"headword": "car park", "meaning_vi": "x"}),
    )
    .await;

    for foreign in [deck(&api, Some(other)).await, deck(&api, None).await] {
        let reply = commit(&api, user, &result, &json!({"deck_id": foreign})).await;
        assert_eq!(reply.status, 404, "{}", reply.text());
    }
    for body in [
        json!({"skip_rows": [0]}),
        json!({"skip_rows": ["1"]}),
        json!({"skip_rows": 1}),
        json!({"deck_id": "x"}),
        json!({"user_id": other}),
    ] {
        assert_eq!(
            commit(&api, user, &result, &body).await.status,
            422,
            "{body}"
        );
    }
    assert_eq!(api.db.count("SELECT count(*) FROM cards").await, 2);

    let body = json!({"deck_id": list, "skip_rows": [2, 2, 999]});
    let used = key();
    let reply = api
        .post_as(user, &commit_path(&result), &body, Some(&used))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    // Six rows: two new cards, one merged; one skipped by hand, one bad, one already saved.
    assert_eq!(
        reply.json(),
        json!({"created": 2, "merged": 1, "skipped": 3})
    );
    let replay = api
        .post_as(user, &commit_path(&result), &body, Some(&used))
        .await;
    assert_eq!((replay.status, replay.json()), (200, reply.json()));
    let again = commit(&api, user, &result, &body).await;
    assert_eq!(
        (again.status, again.code()),
        (409, "ALREADY_COMMITTED".to_owned())
    );

    let made: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT headword, origin, autofill, needs_check FROM cards \
         WHERE user_id = $1 AND origin = 'import' ORDER BY headword",
    )
    .bind(user)
    .fetch_all(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(
        made,
        [
            (
                "curator".to_owned(),
                "import".to_owned(),
                "pending".to_owned(),
                false
            ),
            (
                "zzyzzq".to_owned(),
                "import".to_owned(),
                "pending".to_owned(),
                true
            ),
        ]
    );
    assert_eq!(api.db.count("SELECT count(*) FROM deck_items").await, 3);

    // Two commits at once save once.
    let second = pasted(&api, user, "cat\ndog\n").await;
    let empty = json!({});
    let (one, two) = tokio::join!(
        commit(&api, user, &second, &empty),
        commit(&api, user, &second, &empty)
    );
    let mut statuses = [one.status, two.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{} / {}", one.text(), two.text());
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM cards WHERE headword IN ('cat', 'dog')")
            .await,
        2
    );

    // A preview lasts a day; the next preview clears the ones that ran out.
    let third = pasted(&api, user, "bird\n").await;
    let theirs = pasted(&api, other, "bird\n").await;
    api.clock.advance(24 * 60 * 60);
    let late = commit(&api, user, &third, &empty).await;
    assert_eq!(
        (late.status, late.code()),
        (409, "IMPORT_EXPIRED".to_owned())
    );
    pasted(&api, user, "fish\n").await;
    assert_eq!(api.db.count("SELECT count(*) FROM card_imports").await, 2);
    assert_eq!(commit(&api, user, &third, &empty).await.status, 404);
    let theirs = commit(&api, other, &theirs, &empty).await;
    assert_eq!(theirs.code(), "IMPORT_EXPIRED", "kept for its owner");
    assert_eq!(api.get_as(user, CARDS).await.status, 200);
}

#[tokio::test]
async fn f07_r01_a_nul_in_a_word_is_a_bad_row() {
    let api = api().await;
    let user = Uuid::now_v7();
    for (good, body) in [
        (
            "ok",
            json!({"kind": "paste", "text": "ok - fine\nab\u{0}cd - x\n"}),
        ),
        (
            "fine",
            json!({"kind": "csv", "text": "fine,fine\nab\u{0}cd,x\n"}),
        ),
    ] {
        let reply = preview(&api, user, &body).await;
        assert_eq!(reply.status, 201, "{body}: {}", reply.text());
        let result = reply.json();
        assert_eq!(
            rows(&result),
            [
                new_row(good, "fine"),
                row("abcd", "x", "error", "INVALID_CHARS")
            ]
        );
        let saved = commit(&api, user, &result, &json!({})).await;
        assert_eq!(saved.status, 200, "{}", saved.text());
        assert_eq!(
            saved.json(),
            json!({"created": 1, "merged": 0, "skipped": 1})
        );
    }
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM cards WHERE headword LIKE 'ab%'")
            .await,
        0
    );
}

/// A word made only of letters, one per number.
fn letters(mut number: usize) -> String {
    let mut word = String::new();
    loop {
        word.push(char::from(b'a' + u8::try_from(number % 26).unwrap()));
        number /= 26;
        if number == 0 {
            return word;
        }
    }
}

#[tokio::test]
async fn f07_r01_more_commits_at_once_than_connections_all_succeed() {
    let api = api().await;
    let user = Uuid::now_v7();
    // The pool of the service holds ten connections.
    let lists = 14;
    let mut previews = Vec::new();
    for list in 0..lists {
        let text: String = (0..120)
            .map(|number| format!("q{} - x\n", letters(list * 1000 + number)))
            .collect();
        previews.push(pasted(&api, user, &text).await);
    }
    let empty = json!({});
    let commits = previews.iter().map(|list| commit(&api, user, list, &empty));
    let replies = futures_util::future::join_all(commits).await;
    for reply in &replies {
        assert_eq!(reply.status, 200, "{}", reply.text());
        assert_eq!(reply.json()["created"], 120);
    }
    let made = api.db.count("SELECT count(*) FROM cards").await;
    assert_eq!(made, i64::try_from(lists * 120).unwrap());
}
