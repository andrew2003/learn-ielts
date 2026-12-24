#![cfg(test)]

use crate::support;

use common::auth::{InternalClaims, Role};
use serde_json::{Value, json};
use support::{Api, Caller, Req, SeedTest, TreeSpec, get, post};
use uuid::Uuid;

const REVIEWED: &str = "content.contribution.reviewed.v1";
const WITHDRAWN: &str = "content.test.withdrawn.v1";
const RESTORED: &str = "content.test.restored.v1";
const COMPLETED: &str = "content.test.completed.v1";
const CLAIM_SECONDS: i64 = 15 * 60;

fn as_role(api: &Api, request: Req, caller: Caller, role: Role) -> Req {
    let claims = InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), api.now())
        .with_user(
            caller.user_id,
            caller.session_id,
            caller.device_id,
            vec![role],
            vec![],
        );
    let token = api.internal_key.sign(&claims).unwrap();
    request.header("X-Internal-Auth", &token)
}

async fn staff_get(api: &Api, staff: Caller, path: &str) -> support::Reply {
    api.send(as_role(api, get(path), staff, Role::Moderator))
        .await
}

async fn staff_post(api: &Api, staff: Caller, path: &str, body: &Value) -> support::Reply {
    api.send(as_role(
        api,
        post(path).fresh_key().json(body),
        staff,
        Role::Moderator,
    ))
    .await
}

fn item_path(item: Uuid) -> String {
    format!("/api/v1/admin/content/queue/{item}")
}

async fn claim(api: &Api, staff: Caller, item: Uuid) -> support::Reply {
    staff_post(
        api,
        staff,
        &format!("{}/claim", item_path(item)),
        &json!({}),
    )
    .await
}

async fn decide(api: &Api, staff: Caller, item: Uuid, body: &Value) -> support::Reply {
    staff_post(api, staff, &format!("{}/decision", item_path(item)), body).await
}

async fn takedown(api: &Api, staff: Caller, test: Uuid) -> support::Reply {
    staff_post(
        api,
        staff,
        &format!("/api/v1/admin/content/tests/{test}/takedown"),
        &json!({"reason": "complaint from a rights holder"}),
    )
    .await
}

async fn reinstate(api: &Api, staff: Caller, test: Uuid) -> support::Reply {
    staff_post(
        api,
        staff,
        &format!("/api/v1/admin/content/tests/{test}/restore"),
        &json!({}),
    )
    .await
}

async fn report(api: &Api, who: Caller, body: &Value) -> support::Reply {
    api.post_json(who, "/api/v1/content-reports", body).await
}

fn about_test(test: Uuid, reason: &str) -> Value {
    json!({"target": {"type": "test", "id": test}, "reason": reason})
}

fn about_question(question: Uuid, reason: &str) -> Value {
    json!({"target": {"type": "question", "id": question}, "reason": reason})
}

struct Draft {
    import: Uuid,
    test: Uuid,
    version: Uuid,
}

async fn draft(api: &Api, owner: Caller, title: &str) -> Draft {
    draft_with(api, owner, title, "user_upload", None).await
}

async fn draft_with(
    api: &Api,
    owner: Caller,
    title: &str,
    source_kind: &str,
    set_title: Option<&str>,
) -> Draft {
    let import = api.import_in_preview(owner).await;
    let spec = TreeSpec::default();
    let mut seed = SeedTest::new(title, &spec);
    seed.import_id = Some(import);
    seed.source_kind = source_kind;
    if let Some(set_title) = set_title {
        seed.test_set_id = Some(api.seed_set(owner.user_id, set_title).await);
        seed.number = Some(1);
    }
    let seeded = api.seed_draft(owner.user_id, &seed).await;
    Draft {
        import,
        test: seeded.test_id,
        version: seeded.version_id,
    }
}

async fn complete_as(
    api: &Api,
    owner: Caller,
    import: Uuid,
    visibility: &str,
    key: Uuid,
) -> support::Reply {
    api.send(
        api.as_user(
            post(&format!("/api/v1/imports/{import}/complete"))
                .key(key)
                .json(&json!({"visibility": visibility, "confirm_warnings": true})),
            owner,
        ),
    )
    .await
}

/// A finished test of `owner` that waits for review.
async fn contributed(api: &Api, owner: Caller, title: &str) -> Draft {
    let made = draft(api, owner, title).await;
    let done = complete_as(api, owner, made.import, "contribute", Uuid::now_v7()).await;
    assert_eq!(done.status, 200, "{}", done.text());
    made
}

/// The open contribution item of a test.
async fn open_item(api: &Api, test: Uuid) -> Uuid {
    sqlx::query_scalar(
        "SELECT id FROM review_items WHERE test_id = $1 AND kind = 'contribution' AND state = 'open'",
    )
    .bind(test)
    .fetch_one(&api.db.pool)
    .await
    .unwrap()
}

async fn item_of(api: &Api, kind: &str, target: Uuid) -> Uuid {
    sqlx::query_scalar(
        "SELECT id FROM review_items WHERE kind = $1 AND target_id = $2 AND state = 'open'",
    )
    .bind(kind)
    .bind(target)
    .fetch_one(&api.db.pool)
    .await
    .unwrap()
}

async fn approve(api: &Api, staff: Caller, made: &Draft) -> Uuid {
    let item = open_item(api, made.test).await;
    assert_eq!(claim(api, staff, item).await.status, 200);
    let done = decide(
        api,
        staff,
        item,
        &json!({"decision": "approve", "seen_version_ids": [made.version]}),
    )
    .await;
    assert_eq!(done.status, 200, "{}", done.text());
    item
}

/// A test that other people may report.
async fn shared(api: &Api, owner: Caller, staff: Caller, title: &str) -> Draft {
    let made = contributed(api, owner, title).await;
    approve(api, staff, &made).await;
    made
}

/// `(visibility, shared_at is set)`.
async fn sharing(api: &Api, test: Uuid) -> (String, bool) {
    sqlx::query_as("SELECT visibility, shared_at IS NOT NULL FROM tests WHERE id = $1")
        .bind(test)
        .fetch_one(&api.db.pool)
        .await
        .unwrap()
}

async fn items(api: &Api, test: Uuid) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT kind, state FROM review_items WHERE test_id = $1 ORDER BY created_at, id",
    )
    .bind(test)
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

async fn open_items(api: &Api) -> i64 {
    api.db
        .count("SELECT count(*) FROM review_items WHERE state = 'open'")
        .await
}

async fn question_ids(api: &Api, version: Uuid) -> Vec<Uuid> {
    sqlx::query_scalar("SELECT id FROM questions WHERE section_version_id = $1 ORDER BY number")
        .bind(version)
        .fetch_all(&api.db.pool)
        .await
        .unwrap()
}

fn row(kind: &str, state: &str) -> (String, String) {
    (kind.to_owned(), state.to_owned())
}

fn private(shared: bool) -> (String, bool) {
    ("private".to_owned(), shared)
}

#[tokio::test]
async fn f01_r11_completing_stays_private_by_default() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let made = draft(&api, owner, "Test 1").await;

    let done = complete_as(&api, owner, made.import, "private", Uuid::now_v7()).await;

    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(sharing(&api, made.test).await, private(false));
    assert!(items(&api, made.test).await.is_empty());
}

#[tokio::test]
async fn f01_r11_contribute_opens_one_item_and_repeats_make_none() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let made = draft(&api, owner, "Test 1").await;
    let key = Uuid::now_v7();

    let first = complete_as(&api, owner, made.import, "contribute", key).await;
    let same_key = complete_as(&api, owner, made.import, "contribute", key).await;
    let new_key = complete_as(&api, owner, made.import, "contribute", Uuid::now_v7()).await;

    for reply in [&first, &same_key, &new_key] {
        assert_eq!(reply.status, 200, "{}", reply.text());
        assert_eq!(reply.json(), json!({"test_ids": [made.test]}));
    }
    assert_eq!(items(&api, made.test).await, [row("contribution", "open")]);
    let (priority, contributor, target): (i16, Uuid, Uuid) = sqlx::query_as(
        "SELECT priority, contributor_id, target_id FROM review_items WHERE test_id = $1",
    )
    .bind(made.test)
    .fetch_one(&api.db.pool)
    .await
    .unwrap();
    assert_eq!(
        (priority, contributor, target),
        (3, owner.user_id, made.test)
    );
    assert_eq!(
        sharing(&api, made.test).await,
        ("contribute".to_owned(), false)
    );
    let events = api.events(COMPLETED).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["visibility"], "contribute");
    let test = api.get_test_as(owner, made.test).await.json();
    assert_eq!(test["visibility"], "contribute");
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM review_log WHERE action = 'contribute'")
            .await,
        1
    );
}

#[tokio::test]
async fn f01_r19_a_book_import_cannot_be_contributed() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let book = draft(&api, owner, "Test 1").await;
    sqlx::query("UPDATE imports SET kind = 'book' WHERE id = $1")
        .bind(book.import)
        .execute(&api.db.pool)
        .await
        .unwrap();
    let file_name = draft(&api, owner, "Test 1").await;
    sqlx::query(
        "UPDATE files SET original_name = 'Cambridge_18.pdf' \
         WHERE id IN (SELECT file_id FROM import_files WHERE import_id = $1)",
    )
    .bind(file_name.import)
    .execute(&api.db.pool)
    .await
    .unwrap();
    let title = draft(&api, owner, "Barron's practice").await;
    let set = draft_with(
        &api,
        owner,
        "Test 1",
        "user_upload",
        Some("British-Council mocks"),
    )
    .await;
    let official = draft_with(&api, owner, "Test 1", "official", None).await;

    for made in [&book, &file_name, &title, &set, &official] {
        let refused = complete_as(&api, owner, made.import, "contribute", Uuid::now_v7()).await;

        assert_eq!(refused.status, 422, "{}", refused.text());
        assert_eq!(refused.code(), "COPYRIGHT_BLOCKED");
        let state: (String, String) = sqlx::query_as(
            "SELECT t.state, v.state FROM tests t JOIN sections s ON s.test_id = t.id \
             JOIN section_versions v ON v.section_id = s.id WHERE t.id = $1",
        )
        .bind(made.test)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
        assert_eq!(state, ("draft".to_owned(), "draft".to_owned()));
        assert_eq!(sharing(&api, made.test).await, private(false));
        assert!(items(&api, made.test).await.is_empty());
    }
    assert!(api.events(COMPLETED).await.is_empty());

    let kept = complete_as(&api, owner, book.import, "private", Uuid::now_v7()).await;
    assert_eq!(kept.status, 200, "a private book is fine: {}", kept.text());
    let offered = api
        .patch_test(owner, book.test, &json!({"visibility": "contribute"}))
        .await;
    assert_eq!(offered.status, 422, "{}", offered.text());
    assert_eq!(offered.code(), "COPYRIGHT_BLOCKED");
    assert_eq!(sharing(&api, book.test).await, private(false));
    assert!(items(&api, book.test).await.is_empty());

    let similar = draft(&api, owner, "Pearsonal notes").await;
    let done = complete_as(&api, owner, similar.import, "contribute", Uuid::now_v7()).await;
    assert_eq!(done.status, 200, "{}", done.text());
}

#[tokio::test]
async fn f01_r19_a_contributed_test_cannot_be_renamed_to_a_publisher() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let made = contributed(&api, owner, "My mock").await;

    let renamed = api
        .patch_test(owner, made.test, &json!({"title": "Cambridge 18"}))
        .await;

    assert_eq!(renamed.status, 422, "{}", renamed.text());
    assert_eq!(renamed.code(), "COPYRIGHT_BLOCKED");
    let title = api.get_test_as(owner, made.test).await.json()["title"].clone();
    assert_eq!(title, "My mock");
    let withdrawn = api
        .patch_test(
            owner,
            made.test,
            &json!({"title": "Cambridge 18", "visibility": "private"}),
        )
        .await;
    assert_eq!(withdrawn.status, 200, "{}", withdrawn.text());
}

#[tokio::test]
async fn f01_r11_owner_withdraws_and_trash_unshares() {
    let api = Api::with_memory().await;
    let (owner, staff, other) = (Caller::new(), Caller::new(), Caller::new());
    let made = contributed(&api, owner, "Test 1").await;

    let withdrawn = api
        .patch_test(owner, made.test, &json!({"visibility": "private"}))
        .await;
    assert_eq!(withdrawn.status, 200, "{}", withdrawn.text());
    assert_eq!(withdrawn.json()["visibility"], "private");
    assert_eq!(
        items(&api, made.test).await,
        [row("contribution", "cancelled")]
    );

    let again = api
        .patch_test(owner, made.test, &json!({"visibility": "contribute"}))
        .await;
    assert_eq!(again.status, 200, "{}", again.text());
    let unchanged = api
        .patch_test(owner, made.test, &json!({"visibility": "contribute"}))
        .await;
    assert_eq!(unchanged.status, 200);
    assert_eq!(
        items(&api, made.test).await,
        [
            row("contribution", "cancelled"),
            row("contribution", "open")
        ]
    );

    approve(&api, staff, &made).await;
    assert_eq!(
        sharing(&api, made.test).await,
        ("contribute".to_owned(), true)
    );
    assert_eq!(
        report(&api, other, &about_test(made.test, "other"))
            .await
            .status,
        201
    );
    let unshared = api
        .patch_test(owner, made.test, &json!({"visibility": "private"}))
        .await;
    assert_eq!(unshared.status, 200, "{}", unshared.text());
    assert_eq!(sharing(&api, made.test).await, private(false));
    assert_eq!(open_items(&api).await, 0, "no report on a private test");

    let offered = api
        .patch_test(owner, made.test, &json!({"visibility": "contribute"}))
        .await;
    assert_eq!(offered.status, 200, "{}", offered.text());
    approve(&api, staff, &made).await;
    assert_eq!(api.delete_test_as(owner, made.test).await.status, 204);
    assert_eq!(sharing(&api, made.test).await, private(false));
    assert_eq!(open_items(&api).await, 0);
    assert_eq!(api.restore_test_as(owner, made.test).await.status, 200);
    assert_eq!(sharing(&api, made.test).await, private(false));
    assert_eq!(open_items(&api).await, 0);

    let pending = contributed(&api, owner, "Test 2").await;
    assert_eq!(api.delete_test_as(owner, pending.test).await.status, 204);
    assert_eq!(
        items(&api, pending.test).await,
        [row("contribution", "cancelled")]
    );
}

#[tokio::test]
async fn f01_r11_b_cannot_change_the_visibility_of_a_test() {
    let api = Api::with_memory().await;
    let (owner, other) = (Caller::new(), Caller::new());
    let made = contributed(&api, owner, "Test 1").await;

    let theirs = api
        .patch_test(other, made.test, &json!({"visibility": "private"}))
        .await;
    let missing = api
        .patch_test(other, Uuid::now_v7(), &json!({"visibility": "private"}))
        .await;

    assert_eq!(theirs.status, 404, "{}", theirs.text());
    assert_eq!(theirs.without_trace(), missing.without_trace());
    assert_eq!(
        sharing(&api, made.test).await,
        ("contribute".to_owned(), false)
    );
    assert_eq!(items(&api, made.test).await, [row("contribution", "open")]);
}

#[tokio::test]
async fn f14_r01_reports_only_on_shared_tests() {
    let api = Api::with_memory().await;
    let (owner, staff, other) = (Caller::new(), Caller::new(), Caller::new());
    let made = contributed(&api, owner, "Test 1").await;
    let questions = question_ids(&api, made.version).await;

    for body in [
        about_test(made.test, "other"),
        about_question(questions[0], "other"),
        about_test(Uuid::now_v7(), "other"),
        about_question(Uuid::now_v7(), "other"),
    ] {
        let hidden = report(&api, other, &body).await;
        assert_eq!(hidden.status, 404, "{}", hidden.text());
    }
    let own = report(&api, owner, &about_test(made.test, "other")).await;
    assert_eq!(own.status, 409, "{}", own.text());
    assert_eq!(own.code(), "NOT_SHARED");
    let own_question = report(&api, owner, &about_question(questions[0], "other")).await;
    assert_eq!(own_question.code(), "NOT_SHARED");

    approve(&api, staff, &made).await;
    let first = report(&api, other, &about_test(made.test, "other")).await;
    assert_eq!(first.status, 201, "{}", first.text());
    let again = report(&api, other, &about_test(made.test, "other")).await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(again.json(), first.json());

    for bad in [
        json!({"target": {"type": "test", "id": made.test}, "reason": "boring"}),
        json!({"target": {"type": "set", "id": made.test}, "reason": "other"}),
        json!({"target": {"type": "test", "id": made.test}, "reason": "other", "reporter_id": owner.user_id}),
        json!({"target": {"type": "test", "id": made.test}, "reason": "other", "detail": "x".repeat(1001)}),
        json!({"target": {"type": "test", "id": made.test}, "reason": "other", "suggested_accepted": ["a"]}),
        json!({"target": {"type": "test", "id": made.test}, "reason": "wrong_answer", "suggested_accepted": []}),
        json!({"target": {"type": "test", "id": made.test}, "reason": "wrong_answer", "suggested_accepted": vec!["a"; 11]}),
        json!({"target": {"type": "test", "id": made.test}, "reason": "wrong_answer", "suggested_accepted": ["x".repeat(201)]}),
        json!({"target": {"type": "test", "id": made.test}, "reason": "other", "detail": "a\u{0}b"}),
    ] {
        let refused = report(&api, other, &bad).await;
        assert_eq!(refused.status, 422, "{bad}: {}", refused.text());
    }

    for question in questions.iter().take(19) {
        let sent = report(&api, other, &about_question(*question, "wrong_content")).await;
        assert_eq!(sent.status, 201, "{}", sent.text());
    }
    let over = report(&api, other, &about_question(questions[20], "wrong_content")).await;
    assert_eq!(over.status, 429, "{}", over.text());
    assert_eq!(over.code(), "RATE_LIMITED");
    let retry: i64 = over.header("retry-after").unwrap().parse().unwrap();
    assert!((1..=24 * 3600).contains(&retry), "{retry}");
    let duplicate = report(&api, other, &about_test(made.test, "other")).await;
    assert_eq!(duplicate.status, 200, "a repeat does not count");
    api.clock.advance(24 * 3600 + 1);
    let next_day = report(&api, other, &about_question(questions[20], "wrong_content")).await;
    assert_eq!(next_day.status, 201, "{}", next_day.text());
}

async fn queue(api: &Api, staff: Caller, query: &str) -> Value {
    let reply = staff_get(api, staff, &format!("/api/v1/admin/content/queue?{query}")).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

fn ids(page: &Value) -> Vec<Uuid> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| Uuid::parse_str(item["id"].as_str().unwrap()).unwrap())
        .collect()
}

#[tokio::test]
async fn f14_r01_queue_orders_copyright_then_three_reporters_then_contributions() {
    let api = Api::with_memory().await;
    let (owner, staff) = (Caller::new(), Caller::new());
    let reporters = [Caller::new(), Caller::new(), Caller::new()];
    let made = shared(&api, owner, staff, "Shared").await;
    let questions = question_ids(&api, made.version).await;
    let (two, three, one) = (questions[0], questions[1], questions[2]);

    for reporter in &reporters[..2] {
        report(&api, *reporter, &about_question(two, "wrong_answer")).await;
    }
    api.clock.advance(10);
    for reason in ["wrong_answer", "bad_audio", "other"] {
        report(&api, reporters[0], &about_question(one, reason)).await;
    }
    api.clock.advance(10);
    let pending = contributed(&api, owner, "Pending").await;
    api.clock.advance(10);
    for reporter in &reporters {
        report(&api, *reporter, &about_question(three, "wrong_answer")).await;
    }
    api.clock.advance(10);
    for reporter in &reporters {
        report(&api, *reporter, &about_test(made.test, "wrong_content")).await;
    }
    api.clock.advance(10);
    let later = contributed(&api, owner, "Later").await;
    api.clock.advance(10);
    let copyright = shared(&api, owner, staff, "Copied").await;
    report(&api, reporters[0], &about_test(copyright.test, "copyright")).await;

    let expected = [
        item_of(&api, "report", copyright.test).await,
        item_of(&api, "report", three).await,
        open_item(&api, pending.test).await,
        open_item(&api, later.test).await,
        item_of(&api, "report", two).await,
        item_of(&api, "report", one).await,
        item_of(&api, "report", made.test).await,
    ];
    let page = queue(&api, staff, "").await;
    assert_eq!(ids(&page), expected);
    let priorities: Vec<i64> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["priority"].as_i64().unwrap())
        .collect();
    assert_eq!(priorities, [1, 2, 3, 3, 4, 4, 4], "test targets stay at 4");
    let first = &page["items"][0];
    assert_eq!(first["kind"], "report");
    assert_eq!(first["test_id"], json!(copyright.test));
    assert_eq!(first["test_title"], "Copied");
    assert_eq!(first["report_count"], 1);
    assert_eq!(first["reasons"], json!(["copyright"]));
    assert_eq!(first["claimed_until"], Value::Null);
    let one_item = &page["items"][5];
    assert_eq!(one_item["report_count"], 3);
    assert_eq!(
        one_item["reasons"],
        json!(["bad_audio", "other", "wrong_answer"])
    );

    let mut walked = Vec::new();
    let mut cursor = String::new();
    loop {
        let page = queue(&api, staff, &format!("limit=2{cursor}")).await;
        walked.extend(ids(&page));
        match page["next_cursor"].as_str() {
            Some(next) => cursor = format!("&cursor={next}"),
            None => break,
        }
    }
    assert_eq!(walked, expected);
    assert_eq!(
        ids(&queue(&api, staff, "kind=contribution").await),
        [expected[2], expected[3]]
    );
    assert_eq!(
        queue(&api, staff, "kind=report").await["items"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    for bad in ["kind=other", "limit=0", "cursor=nope"] {
        let refused = staff_get(&api, staff, &format!("/api/v1/admin/content/queue?{bad}")).await;
        assert!(
            [400, 422].contains(&refused.status),
            "{bad}: {}",
            refused.text()
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f14_r01_two_moderators_one_claim() {
    let api = Api::with_memory().await;
    let (owner, first, second) = (Caller::new(), Caller::new(), Caller::new());
    let made = contributed(&api, owner, "Test 1").await;
    let item = open_item(&api, made.test).await;

    let (a, b) = tokio::join!(claim(&api, first, item), claim(&api, second, item));

    let (winner, loser, won, lost) = if a.status == 200 {
        (first, second, a, b)
    } else {
        (second, first, b, a)
    };
    assert_eq!(won.status, 200, "{}", won.text());
    assert_eq!(lost.status, 409, "{}", lost.text());
    assert_eq!(lost.code(), "ALREADY_CLAIMED");
    assert!(won.json()["claimed_until"].is_string());
    let seen_by_winner = queue(&api, winner, "").await["items"][0].clone();
    assert_eq!(seen_by_winner["claimed_by_me"], true);
    assert_eq!(seen_by_winner["claimed_by_other"], false);
    assert_eq!(seen_by_winner["claimed_until"], won.json()["claimed_until"]);
    let seen_by_loser = queue(&api, loser, "").await["items"][0].clone();
    assert_eq!(seen_by_loser["claimed_by_me"], false);
    assert_eq!(seen_by_loser["claimed_by_other"], true);

    api.clock.advance(CLAIM_SECONDS - 60);
    assert_eq!(claim(&api, winner, item).await.status, 200, "renews");
    api.clock.advance(CLAIM_SECONDS - 60);
    assert_eq!(claim(&api, loser, item).await.status, 409);
    api.clock.advance(61);
    let freed = queue(&api, loser, "").await["items"][0].clone();
    assert_eq!(freed["claimed_until"], Value::Null);
    assert_eq!(freed["claimed_by_other"], false);
    assert_eq!(claim(&api, loser, item).await.status, 200);
    let stale = decide(
        &api,
        winner,
        item,
        &json!({"decision": "approve", "seen_version_ids": [made.version]}),
    )
    .await;
    assert_eq!(stale.code(), "NOT_CLAIMED", "{}", stale.text());
    let admin = api
        .send(as_role(&api, get(&item_path(item)), winner, Role::Admin))
        .await;
    assert_eq!(admin.status, 200, "{}", admin.text());
    let unknown = claim(&api, winner, Uuid::now_v7()).await;
    assert_eq!(unknown.status, 404);
}

#[tokio::test]
async fn f14_r08_a_learner_is_refused_on_every_admin_call() {
    let api = Api::with_memory().await;
    let (owner, staff, learner) = (Caller::new(), Caller::new(), Caller::new());
    let made = contributed(&api, owner, "Test 1").await;
    let item = open_item(&api, made.test).await;
    let live = shared(&api, owner, staff, "Test 2").await;
    let tests = format!("/api/v1/admin/content/tests/{}", live.test);
    let decision =
        json!({"decision": "reject", "reason": "no", "seen_version_ids": [made.version]});
    let calls: [(&'static str, String, Value); 6] = [
        ("GET", "/api/v1/admin/content/queue".to_owned(), json!({})),
        ("GET", item_path(item), json!({})),
        ("POST", format!("{}/claim", item_path(item)), json!({})),
        ("POST", format!("{}/decision", item_path(item)), decision),
        ("POST", format!("{tests}/takedown"), json!({"reason": "no"})),
        ("POST", format!("{tests}/restore"), json!({})),
    ];

    for (method, path, body) in &calls {
        let request = || match *method {
            "GET" => get(path),
            _ => post(path).fresh_key().json(body),
        };
        for caller in [learner, owner] {
            let refused = api.send(api.as_user(request(), caller)).await;
            assert_eq!(refused.status, 403, "{method} {path}: {}", refused.text());
            assert_eq!(refused.code(), "FORBIDDEN");
        }
        let anonymous = api.send(request()).await;
        assert_eq!(anonymous.status, 401, "{method} {path}");
        let service = api.send(api.as_service(request(), "learning")).await;
        assert_eq!(service.status, 401, "{method} {path}");
    }

    assert_eq!(items(&api, made.test).await, [row("contribution", "open")]);
    let claimed: Option<Uuid> =
        sqlx::query_scalar("SELECT claimed_by FROM review_items WHERE id = $1")
            .bind(item)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(claimed, None);
    assert!(api.events(WITHDRAWN).await.is_empty());
    assert_eq!(api.get_test_as(owner, live.test).await.status, 200);
}

#[tokio::test]
async fn f14_r01_decision_needs_claim_reason_and_current_versions() {
    let api = Api::with_memory().await;
    let (owner, staff, other) = (Caller::new(), Caller::new(), Caller::new());
    let made = contributed(&api, owner, "Test 1").await;
    let item = open_item(&api, made.test).await;
    let approve_it = json!({"decision": "approve", "seen_version_ids": [made.version]});

    let unclaimed = decide(&api, staff, item, &approve_it).await;
    assert_eq!(unclaimed.status, 409, "{}", unclaimed.text());
    assert_eq!(unclaimed.code(), "NOT_CLAIMED");
    assert_eq!(claim(&api, other, item).await.status, 200);
    assert_eq!(
        decide(&api, staff, item, &approve_it).await.code(),
        "NOT_CLAIMED"
    );
    api.clock.advance(CLAIM_SECONDS + 1);
    assert_eq!(
        decide(&api, other, item, &approve_it).await.code(),
        "NOT_CLAIMED",
        "an expired claim is no claim"
    );
    assert_eq!(claim(&api, staff, item).await.status, 200);

    for (body, status, code) in [
        (
            json!({"decision": "return", "seen_version_ids": [made.version]}),
            422,
            "VALIDATION_FAILED",
        ),
        (
            json!({"decision": "reject", "reason": "   ", "seen_version_ids": [made.version]}),
            422,
            "VALIDATION_FAILED",
        ),
        (
            json!({"decision": "reject", "reason": "x".repeat(501), "seen_version_ids": [made.version]}),
            422,
            "VALIDATION_FAILED",
        ),
        (json!({"decision": "approve"}), 422, "VALIDATION_FAILED"),
        (
            json!({"decision": "maybe", "seen_version_ids": [made.version]}),
            422,
            "VALIDATION_FAILED",
        ),
        (
            json!({"decision": "approve", "seen_version_ids": [Uuid::now_v7()]}),
            409,
            "CONTENT_CHANGED",
        ),
        (
            json!({"decision": "approve", "seen_version_ids": [made.version, Uuid::now_v7()]}),
            409,
            "CONTENT_CHANGED",
        ),
        (
            json!({"decision": "approve", "seen_version_ids": []}),
            409,
            "CONTENT_CHANGED",
        ),
        (
            json!({"decision": "approve_edited", "seen_version_ids": [made.version]}),
            422,
            "NOT_AVAILABLE",
        ),
    ] {
        let refused = decide(&api, staff, item, &body).await;
        assert_eq!(refused.status, status, "{body}: {}", refused.text());
        assert_eq!(refused.code(), code, "{body}");
    }
    assert_eq!(items(&api, made.test).await, [row("contribution", "open")]);
    assert_eq!(
        sharing(&api, made.test).await,
        ("contribute".to_owned(), false)
    );
    assert!(api.events(REVIEWED).await.is_empty());
    assert_eq!(
        decide(&api, staff, Uuid::now_v7(), &approve_it)
            .await
            .status,
        404
    );

    assert_eq!(decide(&api, staff, item, &approve_it).await.status, 200);
    for late in [
        decide(&api, staff, item, &approve_it).await,
        claim(&api, staff, item).await,
    ] {
        assert_eq!(late.status, 409, "{}", late.text());
        assert_eq!(late.code(), "ALREADY_DECIDED");
    }

    report(&api, other, &about_test(made.test, "other")).await;
    let reported = item_of(&api, "report", made.test).await;
    assert_eq!(claim(&api, staff, reported).await.status, 200);
    let returned = decide(
        &api,
        staff,
        reported,
        &json!({"decision": "return", "reason": "no"}),
    )
    .await;
    assert_eq!(returned.status, 422, "{}", returned.text());
    let no_reason = decide(&api, staff, reported, &json!({"decision": "reject"})).await;
    assert_eq!(no_reason.status, 422);
    let accepted = decide(&api, staff, reported, &json!({"decision": "approve"})).await;
    assert_eq!(accepted.status, 200, "{}", accepted.text());
    assert_eq!(
        accepted.json(),
        json!({"item_id": reported, "state": "approved"})
    );
    assert_eq!(
        sharing(&api, made.test).await,
        ("contribute".to_owned(), true),
        "a report never changes the test"
    );
    assert_eq!(api.events(REVIEWED).await.len(), 1, "no event for a report");
}

#[tokio::test]
async fn f14_r18_each_decision_emits_one_event_for_the_contributor() {
    let api = Api::with_memory().await;
    let staff = Caller::new();

    for (decision, state, visibility, shared_after) in [
        ("approve", "approved", "contribute", true),
        ("return", "returned", "private", false),
        ("reject", "rejected", "private", false),
    ] {
        let owner = Caller::new();
        let made = contributed(&api, owner, "Test 1").await;
        let item = open_item(&api, made.test).await;
        assert_eq!(claim(&api, staff, item).await.status, 200);
        let body = json!({
            "decision": decision,
            "reason": "SECRET-REASON",
            "seen_version_ids": [made.version],
        });
        let key = Uuid::now_v7();
        let send = || {
            api.send(as_role(
                &api,
                post(&format!("{}/decision", item_path(item)))
                    .key(key)
                    .json(&body),
                staff,
                Role::Moderator,
            ))
        };

        let done = send().await;
        let replayed = send().await;

        assert_eq!(done.status, 200, "{}", done.text());
        assert_eq!(done.json(), json!({"item_id": item, "state": state}));
        assert_eq!(replayed.json(), done.json());
        assert_eq!(
            sharing(&api, made.test).await,
            (visibility.to_owned(), shared_after)
        );
        let sent: Vec<(Value, Option<Uuid>)> = sqlx::query_as(
            "SELECT payload, user_id FROM outbox_events \
             WHERE subject = $1 AND payload->>'target_id' = $2",
        )
        .bind(REVIEWED)
        .bind(made.test.to_string())
        .fetch_all(&api.db.pool)
        .await
        .unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].0,
            json!({
                "contribution_id": item,
                "contributor_id": owner.user_id,
                "target_type": "test",
                "target_id": made.test,
                "decision": decision,
            })
        );
        assert_eq!(
            sent[0].1,
            Some(owner.user_id),
            "the header is the contributor"
        );
        let kept: (Option<String>, Option<Uuid>) =
            sqlx::query_as("SELECT reason, decided_by FROM review_items WHERE id = $1")
                .bind(item)
                .fetch_one(&api.db.pool)
                .await
                .unwrap();
        assert_eq!(
            kept,
            (Some("SECRET-REASON".to_owned()), Some(staff.user_id))
        );
    }
}

#[tokio::test]
async fn f14_r06_queue_detail_hides_reporters_and_closed_items() {
    let api = Api::with_memory().await;
    let (owner, staff) = (Caller::new(), Caller::new());
    let reporter = Caller::new();
    let made = contributed(&api, owner, "Test 1").await;
    let file: Uuid = sqlx::query_scalar("SELECT file_id FROM import_files WHERE import_id = $1")
        .bind(made.import)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO import_pages (id, import_id, file_id, pdf_page, storage_key, created_at) \
         VALUES ($1, $2, $3, 3, 'imports/a/b/c/p003.jpg', $4)",
    )
    .bind(Uuid::now_v7())
    .bind(made.import)
    .bind(file)
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();
    let contribution = open_item(&api, made.test).await;

    let waiting = staff_get(&api, staff, &item_path(contribution)).await;

    assert_eq!(waiting.status, 200, "{}", waiting.text());
    let body = waiting.json();
    assert_eq!(body["id"], json!(contribution));
    assert_eq!(body["kind"], "contribution");
    assert_eq!(body["report_count"], 0);
    assert_eq!(body["reports"], json!([]));
    assert_eq!(body["sections"].as_array().unwrap().len(), 1);
    let section = &body["sections"][0];
    assert_eq!(section["skill"], "listening");
    assert_eq!(section["version_id"], json!(made.version));
    assert_eq!(
        section["section_id"],
        json!(api.section_of(made.test).await)
    );
    let question = support::question_of(&section["preview"], 1);
    assert_eq!(question["answers"]["effective"]["accepted"], json!(["a1"]));
    let media = body["media"].as_array().unwrap();
    let labels: Vec<(&str, &str)> = media
        .iter()
        .map(|m| (m["kind"].as_str().unwrap(), m["label"].as_str().unwrap()))
        .collect();
    assert_eq!(
        labels,
        [
            ("audio", "part-1"),
            ("audio", "part-2"),
            ("audio", "part-3"),
            ("audio", "part-4"),
            ("page", "page-1"),
        ]
    );
    assert!(
        media
            .iter()
            .all(|m| m["url"].is_string() && m["expires_at"].is_string())
    );

    approve(&api, staff, &made).await;
    assert_eq!(
        staff_get(&api, staff, &item_path(contribution))
            .await
            .status,
        404
    );
    let question_id = question_ids(&api, made.version).await[0];
    let sent = report(
        &api,
        reporter,
        &json!({
            "target": {"type": "question", "id": question_id},
            "reason": "wrong_answer",
            "detail": "the speaker says library",
            "suggested_accepted": ["library", "a library"],
        }),
    )
    .await;
    assert_eq!(sent.status, 201, "{}", sent.text());
    let reported = item_of(&api, "report", question_id).await;

    let seen = staff_get(&api, staff, &item_path(reported)).await;
    let list = staff_get(&api, staff, "/api/v1/admin/content/queue").await;

    assert_eq!(seen.status, 200, "{}", seen.text());
    let reports = seen.json()["reports"].clone();
    assert_eq!(reports[0]["reason"], "wrong_answer");
    assert_eq!(reports[0]["detail"], "the speaker says library");
    assert_eq!(
        reports[0]["suggested_accepted"],
        json!(["library", "a library"])
    );
    let keys: Vec<&String> = reports[0].as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        ["created_at", "detail", "reason", "suggested_accepted"]
    );
    for text in [seen.text(), list.text()] {
        assert!(!text.contains(&reporter.user_id.to_string()), "{text}");
        assert!(!text.contains("reporter"), "{text}");
    }
    assert_eq!(
        staff_get(&api, staff, &item_path(Uuid::now_v7()))
            .await
            .status,
        404
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f14_r01_owner_withdraw_races_approve() {
    let api = Api::with_memory().await;
    let (owner, staff) = (Caller::new(), Caller::new());
    let made = contributed(&api, owner, "Test 1").await;

    for round in 0..25 {
        let offered = api
            .patch_test(owner, made.test, &json!({"visibility": "contribute"}))
            .await;
        assert_eq!(offered.status, 200, "{}", offered.text());
        let item = open_item(&api, made.test).await;
        assert_eq!(claim(&api, staff, item).await.status, 200);
        let body = json!({"decision": "approve", "seen_version_ids": [made.version]});
        let withdraw = json!({"visibility": "private"});

        let (patched, decided) = tokio::join!(
            api.patch_test(owner, made.test, &withdraw),
            decide(&api, staff, item, &body),
        );

        assert_eq!(patched.status, 200, "round {round}: {}", patched.text());
        assert!(
            decided.status == 200 || decided.code() == "ALREADY_DECIDED",
            "round {round}: {}",
            decided.text()
        );
        assert_eq!(
            sharing(&api, made.test).await,
            private(false),
            "round {round}: a withdrawn test is never shared"
        );
        assert_eq!(open_items(&api).await, 0, "round {round}");
    }
}

#[tokio::test]
async fn f11_r03_takedown_and_restore_emit_once() {
    let api = Api::with_memory().await;
    let (owner, staff, other) = (Caller::new(), Caller::new(), Caller::new());
    let made = shared(&api, owner, staff, "Test 1").await;
    let unshared = contributed(&api, owner, "Test 2").await;

    for test in [unshared.test, Uuid::now_v7()] {
        assert_eq!(takedown(&api, staff, test).await.status, 404);
        assert_eq!(reinstate(&api, staff, test).await.status, 404);
    }
    let blank = staff_post(
        &api,
        staff,
        &format!("/api/v1/admin/content/tests/{}/takedown", made.test),
        &json!({"reason": " "}),
    )
    .await;
    assert_eq!(blank.status, 422, "{}", blank.text());
    let visible = reinstate(&api, staff, made.test).await;
    assert_eq!(visible.status, 204, "{}", visible.text());
    assert!(api.events(RESTORED).await.is_empty());

    for _ in 0..2 {
        let down = takedown(&api, staff, made.test).await;
        assert_eq!(down.status, 204, "{}", down.text());
    }
    let gone = api.get_test_as(owner, made.test).await;
    assert_eq!(gone.status, 410, "{}", gone.text());
    assert_eq!(
        report(&api, other, &about_test(made.test, "other"))
            .await
            .status,
        404
    );
    assert_eq!(
        api.events(WITHDRAWN).await,
        [json!({"test_id": made.test, "version_ids": [made.version], "reason_code": "complaint"})]
    );
    let note: String = sqlx::query_scalar("SELECT note FROM review_log WHERE action = 'takedown'")
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(note, "complaint from a rights holder");

    for _ in 0..2 {
        assert_eq!(reinstate(&api, staff, made.test).await.status, 204);
    }
    assert_eq!(api.get_test_as(owner, made.test).await.status, 200);
    assert_eq!(
        api.events(RESTORED).await,
        [json!({"test_id": made.test, "version_ids": [made.version]})]
    );

    assert_eq!(takedown(&api, staff, made.test).await.status, 204);
    assert_eq!(api.delete_test_as(owner, made.test).await.status, 204);
    let restored = api.restore_test_as(owner, made.test).await;
    assert_eq!(restored.status, 200, "{}", restored.text());
    assert_eq!(restored.json()["id"], json!(made.test));
    assert_eq!(restored.json()["title"], "Test 1");
    assert_eq!(restored.json()["skills"], json!(["listening"]));
    let hidden = api.get_test_as(owner, made.test).await;
    assert_eq!(hidden.status, 410, "{}", hidden.text());
    assert_eq!(hidden.code(), "WITHDRAWN");
    let again = api.restore_test_as(owner, made.test).await;
    assert_eq!(again.status, 404, "{}", again.text());
    assert_eq!(
        reinstate(&api, staff, made.test).await.status,
        204,
        "a withdrawn test can be opened again even when it is no longer shared"
    );
    assert_eq!(api.get_test_as(owner, made.test).await.status, 200);
    assert_eq!(sharing(&api, made.test).await, private(false));
}

#[tokio::test]
async fn f14_r01_writes_need_an_idempotency_key() {
    let api = Api::with_memory().await;
    let (owner, staff) = (Caller::new(), Caller::new());
    let made = contributed(&api, owner, "Test 1").await;
    let item = open_item(&api, made.test).await;

    let claimed = api
        .send(as_role(
            &api,
            post(&format!("{}/claim", item_path(item))),
            staff,
            Role::Moderator,
        ))
        .await;
    let reported = api
        .send(api.as_user(
            post("/api/v1/content-reports").json(&about_test(made.test, "other")),
            owner,
        ))
        .await;

    for reply in [claimed, reported] {
        assert_eq!(reply.status, 400, "{}", reply.text());
        assert_eq!(reply.code(), "IDEMPOTENCY_KEY_REQUIRED");
    }
}

async fn audit_rows(api: &Api) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('actor_id', actor_id, 'actor_role', actor_role, \
             'action', action, 'target_type', target_type, 'target_id', target_id, \
             'before', before, 'after', after, 'reason', reason) \
         FROM audit_log ORDER BY id",
    )
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

async fn audit_page(api: &Api, caller: Caller, role: Role, query: &str) -> support::Reply {
    let path = format!("/api/v1/admin/audit/content{query}");
    api.send(as_role(api, get(&path), caller, role)).await
}

#[tokio::test]
async fn f14_r06_each_admin_write_logs_once() {
    let api = Api::with_memory().await;
    let (owner, staff) = (Caller::new(), Caller::new());
    let made = contributed(&api, owner, "Test 1").await;
    let item = open_item(&api, made.test).await;
    let decision = format!("{}/decision", item_path(item));
    let approve_it = json!({"decision": "approve", "seen_version_ids": [made.version]});

    let unclaimed = decide(&api, staff, item, &approve_it).await;
    assert_eq!(unclaimed.status, 409, "{}", unclaimed.text());
    assert_eq!(claim(&api, staff, item).await.status, 200);
    assert_eq!(audit_rows(&api).await, Vec::<Value>::new());

    let key = Uuid::now_v7();
    for _ in 0..2 {
        let request = post(&decision).key(key).json(&approve_it);
        let decided = api
            .send(as_role(&api, request, staff, Role::Moderator))
            .await;
        assert_eq!(decided.status, 200, "{}", decided.text());
    }
    let decided = json!({
        "actor_id": staff.user_id,
        "actor_role": "moderator",
        "action": "content.review_decision",
        "target_type": "review_item",
        "target_id": item.to_string(),
        "before": {"state": "open"},
        "after": {"state": "approved", "kind": "contribution", "test_id": made.test},
        "reason": null,
    });
    assert_eq!(audit_rows(&api).await, std::slice::from_ref(&decided));

    let long = "r".repeat(400);
    let taken = staff_post(
        &api,
        staff,
        &format!("/api/v1/admin/content/tests/{}/takedown", made.test),
        &json!({"reason": long}),
    )
    .await;
    assert_eq!(taken.status, 204, "{}", taken.text());
    assert_eq!(takedown(&api, staff, made.test).await.status, 204);
    assert_eq!(reinstate(&api, staff, made.test).await.status, 204);
    assert_eq!(reinstate(&api, staff, made.test).await.status, 204);
    assert_eq!(takedown(&api, staff, Uuid::now_v7()).await.status, 404);

    let rows = audit_rows(&api).await;
    let change = |action: &str, before: bool, reason: Value| {
        json!({
            "actor_id": staff.user_id,
            "actor_role": "moderator",
            "action": action,
            "target_type": "test",
            "target_id": made.test.to_string(),
            "before": {"withdrawn": before},
            "after": {"withdrawn": !before},
            "reason": reason,
        })
    };
    assert_eq!(
        rows,
        [
            decided,
            change("content.test_takedown", false, json!("r".repeat(200))),
            change("content.test_reinstate", true, Value::Null),
        ]
    );
}

#[tokio::test]
async fn f14_r06_only_an_admin_reads_the_content_audit_log() {
    let api = Api::with_memory().await;
    let (owner, staff) = (Caller::new(), Caller::new());
    let made = shared(&api, owner, staff, "Test 1").await;
    assert_eq!(takedown(&api, staff, made.test).await.status, 204);

    for role in [Role::Learner, Role::Moderator] {
        let refused = audit_page(&api, staff, role, "").await;
        assert_eq!(refused.status, 403, "{}", refused.text());
    }
    let admin = Caller::new();
    let page = audit_page(&api, admin, Role::Admin, "?limit=1").await;
    assert_eq!(page.status, 200, "{}", page.text());
    let body = page.json();
    assert_eq!(body["items"][0]["action"], "content.test_takedown");
    let cursor = body["next_cursor"].as_str().unwrap();
    let rest = audit_page(&api, admin, Role::Admin, &format!("?cursor={cursor}")).await;
    assert_eq!(rest.json()["items"][0]["action"], "content.review_decision");
    assert_eq!(rest.json()["next_cursor"], Value::Null);
}
