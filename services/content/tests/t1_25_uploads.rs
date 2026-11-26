#![cfg(test)]

mod support;

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::json;
use support::{Api, Caller, MIB, bytes_with_head, delete, get, post, sha};
use uuid::Uuid;

const PDF_HEAD: &[u8] = b"%PDF-1.7\n";
const MP3_HEAD: &[u8] = b"ID3\x04\x00\x00\x00\x00\x00\x00";

/// Removes every object a test left in the S3 mock.
async fn clean_store(api: &Api) {
    let keys: Vec<String> = sqlx::query_scalar("SELECT object_key FROM uploads")
        .fetch_all(&api.db.pool)
        .await
        .unwrap();
    for key in keys {
        let _ = api.state.objects.delete(&key).await;
    }
}

#[tokio::test]
async fn f01_r30_limits_by_kind_413_before_any_file_store_call() {
    let api = Api::with_memory().await;
    let caller = Caller::new();
    for (name, size) in [
        ("a.mp3", 150 * MIB + 1),
        ("a.pdf", 200 * MIB + 1),
        ("a.png", 20 * MIB + 1),
        ("a.docx", 50 * MIB + 1),
    ] {
        let reply = api.create_upload(caller, name, size, &sha(1)).await;
        assert_eq!(reply.status, 413, "{name}: {}", reply.text());
        assert_eq!(reply.code(), "FILE_TOO_LARGE");
        assert_eq!(
            reply.header("content-type").as_deref(),
            Some("application/problem+json")
        );
    }
    let memory = api.memory.as_ref().unwrap();
    assert!(memory.created_keys().is_empty());
    assert_eq!(api.db.count("SELECT count(*) FROM uploads").await, 0);

    for (index, (name, size)) in [
        ("a.mp3", 150 * MIB),
        ("a.pdf", 200 * MIB),
        ("a.png", 20 * MIB),
        ("a.docx", 50 * MIB),
    ]
    .into_iter()
    .enumerate()
    {
        let seed = u8::try_from(index).unwrap() + 10;
        let reply = api.create_upload(caller, name, size, &sha(seed)).await;
        assert_eq!(reply.status, 201, "{name}: {}", reply.text());
    }
}

#[tokio::test]
async fn f01_r02_unknown_and_old_extensions_are_415() {
    let api = Api::with_memory().await;
    let caller = Caller::new();
    for name in [
        "setup.exe",
        "old.doc",
        "noextension",
        ".hidden",
        "archive.zip",
    ] {
        let reply = api.create_upload(caller, name, 1000, &sha(2)).await;
        assert_eq!(reply.status, 415, "{name}: {}", reply.text());
        assert_eq!(reply.code(), "UNSUPPORTED_FILE_TYPE");
    }
    assert!(api.memory.as_ref().unwrap().created_keys().is_empty());
    for name in ["a.PDF", "b.Jpeg", "c.m4a"] {
        let reply = api.create_upload(caller, name, 1000, &sha(3)).await;
        assert_eq!(reply.status, 201, "{name}: {}", reply.text());
        let upload = reply.json()["upload_id"].as_str().unwrap().to_owned();
        assert_eq!(api.cancel(caller, &upload).await.status, 204);
    }
}

#[tokio::test]
async fn create_upload_body_is_checked_field_by_field() {
    let api = Api::with_memory().await;
    let caller = Caller::new();
    let cases = [
        json!({"filename": "a.pdf", "size_bytes": 10, "sha256": sha(1)}),
        json!({"filename": "a.pdf", "size_bytes": 0, "sha256": sha(1), "purpose": "import"}),
        json!({"filename": "a.pdf", "size_bytes": 10, "sha256": "ABC", "purpose": "import"}),
        json!({"filename": "a.pdf", "size_bytes": 10, "sha256": sha(1), "purpose": "other"}),
        json!({"filename": "  ", "size_bytes": 10, "sha256": sha(1), "purpose": "import"}),
        json!({"filename": "a.pdf", "size_bytes": 10, "sha256": sha(1), "purpose": "import", "owner_id": "x"}),
    ];
    for body in cases {
        let reply = api
            .send(api.as_user(post("/api/v1/uploads").fresh_key().json(&body), caller))
            .await;
        assert_eq!(reply.status, 422, "{body}: {}", reply.text());
        assert_eq!(reply.code(), "VALIDATION_FAILED");
        assert!(
            reply.json()["errors"]
                .as_array()
                .is_some_and(|e| !e.is_empty())
        );
    }
    let broken = api
        .send(api.as_user(post("/api/v1/uploads").fresh_key().raw("{"), caller))
        .await;
    assert_eq!(broken.status, 400);
    let anonymous = api
        .send(post("/api/v1/uploads").fresh_key().json(&json!({})))
        .await;
    assert_eq!(anonymous.status, 401);
    assert!(api.memory.as_ref().unwrap().created_keys().is_empty());
}

#[tokio::test]
async fn f01_r29_mp3_that_is_a_pdf_is_refused_with_type_mismatch_and_the_object_is_removed() {
    let api = Api::with_s3().await;
    let caller = Caller::new();
    let fake = vec![bytes_with_head(PDF_HEAD, 4096)];
    let (reply, upload_id) = api.upload_all(caller, "a.mp3", &fake, &sha(4)).await;
    assert_eq!(reply.status, 415, "{}", reply.text());
    assert_eq!(reply.code(), "TYPE_MISMATCH");

    let (key, state, code): (String, String, Option<String>) =
        sqlx::query_as("SELECT object_key, state, reject_code FROM uploads WHERE id = $1")
            .bind(Uuid::parse_str(&upload_id).unwrap())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(state, "rejected");
    assert_eq!(code.as_deref(), Some("TYPE_MISMATCH"));
    assert_eq!(api.db.count("SELECT count(*) FROM files").await, 0);
    let gone = api.state.objects.read_head(&key, 16).await;
    assert!(gone.is_err(), "the refused object is removed: {gone:?}");
    let state = api.get_upload(caller, &upload_id).await;
    assert_eq!(state.json()["state"], "cancelled");

    let wav = {
        let mut head = b"RIFF\x24\x00\x00\x00WAVEfmt ".to_vec();
        head.resize(64, 0);
        vec![head]
    };
    let (reply, _) = api.upload_all(caller, "b.mp3", &wav, &sha(5)).await;
    assert_eq!(reply.status, 415, "an mp3 that is a wav: {}", reply.text());
    clean_store(&api).await;
}

#[tokio::test]
async fn f01_r09_upload_continues_with_missing_parts_after_a_network_drop() {
    let api = Api::with_s3().await;
    let caller = Caller::new();
    let parts = [
        bytes_with_head(MP3_HEAD, 5 * MIB),
        vec![7u8; 5 * MIB],
        vec![9u8; 5 * MIB],
    ];
    let size: usize = parts.iter().map(Vec::len).sum();
    let first = api
        .create_upload(caller, "listening.mp3", size, &sha(6))
        .await;
    assert_eq!(first.status, 201, "{}", first.text());
    let body = first.json();
    let upload_id = body["upload_id"].as_str().unwrap().to_owned();
    assert_eq!(body["part_size_bytes"], 5 * MIB);
    assert_eq!(body["parts"].as_array().unwrap().len(), 3);
    let url_of = |body: &serde_json::Value, index: usize| {
        body["parts"][index]["url"].as_str().unwrap().to_owned()
    };
    let etag1 = api.put_part(&url_of(&body, 0), &parts[0]).await;

    let state = api.get_upload(caller, &upload_id).await;
    assert_eq!(state.status, 200);
    assert_eq!(state.json()["state"], "open");
    assert_eq!(state.json()["parts_done"], json!([1]));

    let early = api
        .complete(caller, &upload_id, &[(1, etag1.clone())])
        .await;
    assert_eq!(early.status, 409, "{}", early.text());
    assert_eq!(early.code(), "PARTS_MISSING");
    let fields: Vec<String> = early.json()["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["field"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(fields, ["etags[1]", "etags[2]"]);
    assert_eq!(
        api.get_upload(caller, &upload_id).await.json()["state"],
        "open"
    );

    let again = api
        .create_upload(caller, "listening.mp3", size, &sha(6))
        .await;
    assert_eq!(again.status, 201);
    let again_body = again.json();
    assert_eq!(again_body["upload_id"], upload_id.as_str());
    let etag2 = api.put_part(&url_of(&again_body, 1), &parts[1]).await;
    let etag3 = api.put_part(&url_of(&again_body, 2), &parts[2]).await;
    assert_eq!(
        api.get_upload(caller, &upload_id).await.json()["parts_done"],
        json!([1, 2, 3])
    );

    let done = api
        .complete(caller, &upload_id, &[(1, etag1), (2, etag2), (3, etag3)])
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(done.json()["kind"], "audio");
    assert!(done.json()["file_id"].as_str().is_some());
    assert_eq!(api.db.count("SELECT count(*) FROM files").await, 1);
    let finished = api.get_upload(caller, &upload_id).await.json();
    assert_eq!(finished["state"], "complete");
    assert_eq!(finished["parts_done"], json!([1, 2, 3]));
    let scan: String = sqlx::query_scalar("SELECT scan_state FROM files")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(scan, "unscanned");
    clean_store(&api).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f01_r09_complete_twice_returns_the_same_file_and_two_at_once_make_one_row() {
    let api = Api::with_memory().await;
    let caller = Caller::new();
    let parts = [bytes_with_head(MP3_HEAD, 2048)];
    let (first, upload_id) = api.upload_all(caller, "a.mp3", &parts, &sha(7)).await;
    assert_eq!(first.status, 200, "{}", first.text());
    let file_id = first.json()["file_id"].clone();
    let etags = vec![(1, "whatever".to_owned())];
    let second = api.complete(caller, &upload_id, &etags).await;
    assert_eq!(second.status, 200);
    assert_eq!(second.json()["file_id"], file_id);

    let racing = [
        bytes_with_head(MP3_HEAD, 4096),
        bytes_with_head(MP3_HEAD, 4096),
    ];
    let created = api.create_upload(caller, "b.mp3", 4096, &sha(8)).await;
    let body = created.json();
    let id = body["upload_id"].as_str().unwrap().to_owned();
    let etag = api
        .put_part(body["parts"][0]["url"].as_str().unwrap(), &racing[0])
        .await;
    let etags = vec![(1, etag)];
    let (a, b) = tokio::join!(
        api.complete(caller, &id, &etags),
        api.complete(caller, &id, &etags)
    );
    assert_eq!(
        (a.status, b.status),
        (200, 200),
        "{} {}",
        a.text(),
        b.text()
    );
    assert_eq!(a.json()["file_id"], b.json()["file_id"]);
    assert_eq!(api.db.count("SELECT count(*) FROM files").await, 2);
}

#[tokio::test]
async fn f01_r29_size_that_differs_from_the_declared_is_file_corrupt() {
    let api = Api::with_s3().await;
    let caller = Caller::new();
    let declared = 11 * MIB;
    let created = api.create_upload(caller, "a.mp3", declared, &sha(9)).await;
    assert_eq!(created.status, 201, "{}", created.text());
    let body = created.json();
    let upload_id = body["upload_id"].as_str().unwrap().to_owned();
    let sizes = [5 * MIB, 5 * MIB, 2 * MIB];
    let mut etags = Vec::new();
    for (index, size) in sizes.iter().enumerate() {
        let bytes = bytes_with_head(MP3_HEAD, *size);
        let url = body["parts"][index]["url"].as_str().unwrap();
        etags.push((
            i64::try_from(index).unwrap() + 1,
            api.put_part(url, &bytes).await,
        ));
    }
    let reply = api.complete(caller, &upload_id, &etags).await;
    assert_eq!(reply.status, 422, "{}", reply.text());
    assert_eq!(reply.code(), "FILE_CORRUPT");
    assert_eq!(reply.json()["errors"][0]["field"], "size_bytes");
    assert_eq!(reply.json()["errors"][0]["code"], "SIZE_MISMATCH");
    let (key, s3_id, state): (String, String, String) =
        sqlx::query_as("SELECT object_key, s3_upload_id, state FROM uploads WHERE id = $1")
            .bind(Uuid::parse_str(&upload_id).unwrap())
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(state, "rejected");
    assert!(api.state.objects.list_parts(&key, &s3_id).await.is_err());
    assert_eq!(api.db.count("SELECT count(*) FROM files").await, 0);
}

#[tokio::test]
async fn f01_r32_same_file_of_user_b_is_never_reported_to_user_a() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let first = api.create_upload(a, "same.pdf", 5000, &sha(11)).await;
    let second = api.create_upload(b, "same.pdf", 5000, &sha(11)).await;
    assert_eq!((first.status, second.status), (201, 201));
    let (id_a, id_b) = (
        first.json()["upload_id"].clone(),
        second.json()["upload_id"].clone(),
    );
    assert_ne!(id_a, id_b);
    let keys: BTreeSet<String> = sqlx::query_scalar("SELECT object_key FROM uploads")
        .fetch_all(&api.db.pool)
        .await
        .unwrap()
        .into_iter()
        .collect();
    assert_eq!(keys.len(), 2);
    let again = api.create_upload(a, "same.pdf", 5000, &sha(11)).await;
    assert_eq!(again.json()["upload_id"], id_a);
    let other_user_key = format!("uploads/{}/", b.user_id);
    assert!(
        !again.text().contains(&other_user_key),
        "A is never given a link that belongs to B"
    );
}

#[tokio::test]
async fn f01_r19_user_b_gets_404_on_upload_ids_of_a() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    let parts = [bytes_with_head(MP3_HEAD, 3000)];
    let (done, upload_id) = api.upload_all(a, "a.mp3", &parts, &sha(12)).await;
    assert_eq!(done.status, 200);
    let file_id = done.json()["file_id"].as_str().unwrap().to_owned();
    let open = api.create_upload(a, "open.pdf", 3000, &sha(13)).await;
    let open_id = open.json()["upload_id"].as_str().unwrap().to_owned();

    let unknown = Uuid::now_v7().to_string();
    let etags = vec![(1, "x".to_owned())];
    for (id, same_as) in [(&upload_id, &unknown), (&open_id, &unknown)] {
        let get_b = api.get_upload(b, id).await;
        let get_unknown = api.get_upload(b, same_as).await;
        assert_eq!(get_b.status, 404);
        assert_eq!(get_b.without_trace(), get_unknown.without_trace());
        let complete_b = api.complete(b, id, &etags).await;
        let complete_unknown = api.complete(b, same_as, &etags).await;
        assert_eq!(complete_b.status, 404);
        assert_eq!(complete_b.without_trace(), complete_unknown.without_trace());
        let cancel_b = api.cancel(b, id).await;
        let cancel_unknown = api.cancel(b, same_as).await;
        assert_eq!(cancel_b.status, 404);
        assert_eq!(cancel_b.without_trace(), cancel_unknown.without_trace());
    }
    let links = |caller: Caller, id: &str| {
        api.send(
            api.as_user(
                post("/api/v1/media/links")
                    .fresh_key()
                    .json(&json!({"items": [{"type": "audio", "id": id}]})),
                caller,
            ),
        )
    };
    let link_b = links(b, &file_id).await;
    let link_unknown = links(b, &unknown).await;
    assert_eq!(link_b.status, 404);
    assert_eq!(link_b.without_trace(), link_unknown.without_trace());
    assert_eq!(links(a, &file_id).await.status, 200);

    assert_eq!(
        api.get_upload(a, &upload_id).await.json()["state"],
        "complete"
    );
    assert_eq!(api.get_upload(a, &open_id).await.json()["state"], "open");
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM files WHERE deleted_at IS NULL")
            .await,
        1
    );
}

#[tokio::test]
async fn f01_r09_cancel_aborts_the_multipart_and_is_409_when_a_section_uses_the_file() {
    let api = Api::with_memory().await;
    let caller = Caller::new();
    let memory = api.memory.clone().unwrap();

    let open = api.create_upload(caller, "a.pdf", 3000, &sha(14)).await;
    let open_id = open.json()["upload_id"].as_str().unwrap().to_owned();
    assert_eq!(memory.open_multiparts(), 1);
    assert_eq!(api.cancel(caller, &open_id).await.status, 204);
    assert_eq!(memory.open_multiparts(), 0);
    assert_eq!(api.cancel(caller, &open_id).await.status, 204, "repeatable");
    assert_eq!(
        api.get_upload(caller, &open_id).await.json()["state"],
        "cancelled"
    );
    let gone = api.complete(caller, &open_id, &[(1, "x".to_owned())]).await;
    assert_eq!(gone.status, 404);

    let (used, used_id) = api
        .upload_all(
            caller,
            "used.mp3",
            &[bytes_with_head(MP3_HEAD, 3000)],
            &sha(15),
        )
        .await;
    assert_eq!(used.status, 200);
    let used_file = Uuid::parse_str(used.json()["file_id"].as_str().unwrap()).unwrap();
    let test_id = {
        use content::store::tree::{NewTest, create_test, ensure_section};
        let mut tx = api.db.pool.begin().await.unwrap();
        let ctx = api.db.ctx();
        let test = create_test(
            &mut tx,
            ctx,
            caller.user_id,
            &NewTest {
                title: "T",
                source_kind: "practice",
                test_set_id: None,
                number: None,
            },
        )
        .await
        .unwrap();
        ensure_section(
            &mut tx,
            ctx,
            caller.user_id,
            test,
            content::domain::tree::Skill::Listening,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        test
    };
    sqlx::query(
        "INSERT INTO section_versions (id, section_id, number, state, revision, created_at) \
         SELECT $1, id, 1, 'draft', 1, now() FROM sections WHERE test_id = $2",
    )
    .bind(Uuid::now_v7())
    .bind(test_id)
    .execute(&api.db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO section_audio (section_version_id, part, position, file_id) \
         SELECT id, 1, 1, $1 FROM section_versions",
    )
    .bind(used_file)
    .execute(&api.db.pool)
    .await
    .unwrap();
    let blocked = api.cancel(caller, &used_id).await;
    assert_eq!(blocked.status, 409, "{}", blocked.text());
    assert_eq!(blocked.code(), "IN_USE");
    assert_eq!(
        api.get_upload(caller, &used_id).await.json()["state"],
        "complete"
    );

    let (free, free_id) = api
        .upload_all(
            caller,
            "free.mp3",
            &[bytes_with_head(MP3_HEAD, 3000)],
            &sha(16),
        )
        .await;
    assert_eq!(free.status, 200);
    let key: String = sqlx::query_scalar("SELECT object_key FROM uploads WHERE id = $1")
        .bind(Uuid::parse_str(&free_id).unwrap())
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert!(memory.has_object(&key));
    assert_eq!(api.cancel(caller, &free_id).await.status, 204);
    assert!(!memory.has_object(&key));
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM files WHERE deleted_at IS NOT NULL")
            .await,
        1
    );
}

#[tokio::test]
async fn f01_r29_open_upload_limit_is_20_per_user_and_429() {
    let api = Api::with_memory().await;
    let (a, b) = (Caller::new(), Caller::new());
    for seed in 0..20u8 {
        let reply = api.create_upload(a, "a.pdf", 1000, &sha(seed + 20)).await;
        assert_eq!(reply.status, 201, "{seed}: {}", reply.text());
    }
    let over = api.create_upload(a, "a.pdf", 1000, &sha(99)).await;
    assert_eq!(over.status, 429, "{}", over.text());
    assert_eq!(over.code(), "RATE_LIMITED");
    assert_eq!(over.header("retry-after").as_deref(), Some("60"));
    let same_file = api.create_upload(a, "a.pdf", 1000, &sha(20)).await;
    assert_eq!(
        same_file.status, 201,
        "an open upload of the same file is returned"
    );
    assert_eq!(
        api.create_upload(b, "a.pdf", 1000, &sha(99)).await.status,
        201
    );
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM uploads WHERE state = 'open'")
            .await,
        21
    );
}

#[tokio::test]
async fn an_upload_that_ran_out_is_cancelled_and_its_file_can_be_asked_again() {
    let api = Api::with_memory().await;
    let caller = Caller::new();
    let first = api.create_upload(caller, "a.pdf", 1000, &sha(40)).await;
    let first_id = first.json()["upload_id"].as_str().unwrap().to_owned();
    api.clock.advance(24 * 3600 + 1);
    let state = api.get_upload(caller, &first_id).await;
    assert_eq!(state.json()["state"], "cancelled");
    let complete = api
        .complete(caller, &first_id, &[(1, "x".to_owned())])
        .await;
    assert_eq!(complete.status, 404);
    let second = api.create_upload(caller, "a.pdf", 1000, &sha(40)).await;
    assert_eq!(second.status, 201);
    assert_ne!(second.json()["upload_id"].as_str().unwrap(), first_id);
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM uploads WHERE state = 'open'")
            .await,
        1
    );
    assert_eq!(api.memory.as_ref().unwrap().open_multiparts(), 1);
}

#[tokio::test]
async fn upload_writes_without_an_idempotency_key_are_400() {
    let api = Api::with_memory().await;
    let caller = Caller::new();
    let any = Uuid::now_v7();
    let body = json!({"filename": "a.pdf", "size_bytes": 1, "sha256": sha(1), "purpose": "import"});
    let writes = [
        post("/api/v1/uploads").json(&body),
        post(&format!("/api/v1/uploads/{any}/complete")).json(&json!({"etags": []})),
        delete(&format!("/api/v1/uploads/{any}")),
        post("/api/v1/media/links").json(&json!({"items": [{"type": "audio", "id": any}]})),
        post("/api/v1/uploads")
            .header("Idempotency-Key", "not-a-uuid")
            .json(&body),
    ];
    for request in writes {
        let reply = api.send(api.as_user(request, caller)).await;
        assert_eq!(reply.status, 400, "{}", reply.text());
        assert_eq!(reply.code(), "IDEMPOTENCY_KEY_REQUIRED");
    }
    assert!(api.memory.as_ref().unwrap().created_keys().is_empty());
}

fn contract_paths() -> BTreeSet<String> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/api/openapi/content.yaml");
    let text = std::fs::read_to_string(path).unwrap();
    let mut paths = BTreeSet::new();
    let mut inside = false;
    for line in text.lines() {
        if line == "paths:" {
            inside = true;
        } else if inside && !line.starts_with(' ') && !line.is_empty() {
            break;
        } else if inside
            && let Some(path) = line.strip_prefix("  /")
            && let Some(path) = path.strip_suffix(':')
        {
            paths.insert(format!("/{path}"));
        }
    }
    paths
}

#[tokio::test]
async fn every_served_route_is_in_the_contract_and_other_paths_are_a_plain_404() {
    let api = Api::with_memory().await;
    let contract = contract_paths();
    for path in content::api::route_paths() {
        assert!(path == "/ready" || contract.contains(path), "{path}");
    }
    let caller = Caller::new();
    for path in [
        "/api/v1/tests/x/y",
        "/api/v1/internal",
        "/internal/v1/snapshots",
        "/api/v1/uploads/x/y/z",
    ] {
        let reply = api.send(api.as_user(get(path), caller)).await;
        assert_eq!(reply.status, 404, "{path}");
        assert_eq!(
            reply.header("content-type").as_deref(),
            Some("application/problem+json")
        );
    }
    let unsigned = api.send(get("/api/v1/uploads/x")).await;
    assert_eq!(unsigned.status, 401);
    let ready = api.send(get("/ready")).await;
    assert_eq!(ready.status, 200);
}
