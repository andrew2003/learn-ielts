//! The AI reads a finished Listening test and proposes labels (F01-R10, F01-R23): the ask after
//! "Hoàn thành", the material it reads, and what is applied to the test.
#![cfg(test)]

use crate::support;

use std::sync::Arc;

use content::ai_media::fake::{Scripted, ScriptedAiMedia};
use content::ai_media::{JobResult, ResultWarning};
use content::domain::tree::{
    Group, Question, SectionContent, Sentence, Skill, Transcript, TranscriptSource,
};
use serde_json::{Value, json};
use support::{Api, Caller, JOB_WAIT, SeedTest, TreeSpec, get, listening_content};
use uuid::Uuid;

struct Finished {
    import: Uuid,
    test_id: Uuid,
    version_id: Uuid,
}

fn sentence(text: &str) -> Sentence {
    Sentence {
        text: text.to_owned(),
        speaker: None,
        start_ms: Some(1_000),
        end_ms: Some(2_000),
        underlined: false,
        words: Vec::new(),
    }
}

/// A Listening test finished through the real "Hoàn thành", with answers nobody may see.
async fn finish(api: &Api, owner: Caller, with_reading: bool) -> Finished {
    let import = api.import_in_preview(owner).await;
    let spec = TreeSpec::default();
    let file = api.db.insert_audio_file(owner.user_id, "part.wav").await;
    let audio: Vec<(i32, Uuid)> = (1..=4).map(|part| (part, file)).collect();
    let mut content = listening_content(&spec, &audio);
    for group in &mut content.groups {
        for question in &mut group.questions {
            for answer in &mut question.answers {
                answer.accepted = vec![format!("ZEBRA{}", question.number)];
            }
        }
    }
    content.transcripts = vec![Transcript {
        part: 1,
        source: TranscriptSource::Book,
        revision: 1,
        sentences: vec![
            sentence("The library opens at nine."),
            sentence("Bring your card."),
        ],
    }];
    let mut seed = SeedTest::new("To classify", &spec);
    seed.import_id = Some(import);
    let seeded = api
        .seed_content(owner.user_id, &seed, &content, audio)
        .await;
    if with_reading {
        let reading = SectionContent {
            groups: vec![Group {
                part: 1,
                position: 1,
                kind: "completion".to_owned(),
                instruction: "Complete.".to_owned(),
                shared_text: None,
                options: None,
                first_question: 1,
                last_question: 1,
                questions: vec![Question {
                    lineage_id: Uuid::now_v7(),
                    number: 1,
                    part: 1,
                    question_type: "completion".to_owned(),
                    prompt: "A ____".to_owned(),
                    body: json!({}),
                    word_limit: None,
                    flags: Vec::new(),
                    answers: Vec::new(),
                    evidence: None,
                }],
            }],
            ..SectionContent::default()
        };
        api.seed_section(
            owner.user_id,
            seeded.test_id,
            Skill::Reading,
            Some(import),
            &reading,
        )
        .await;
    }
    let done = api
        .complete_import(owner, import, true, Uuid::now_v7())
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    Finished {
        import,
        test_id: seeded.test_id,
        version_id: seeded.version_id,
    }
}

fn result_of(output: Value, warnings: &[&str]) -> Scripted {
    Scripted::Done(JobResult {
        schema: "classify@1".to_owned(),
        output: Some(output),
        warnings: warnings
            .iter()
            .map(|path| ResultWarning {
                path: (*path).to_owned(),
                code: "NEEDS_CHECK".to_owned(),
            })
            .collect(),
    })
}

fn scripted(outcome: Scripted) -> Arc<ScriptedAiMedia> {
    Arc::new(ScriptedAiMedia::new(move |_| outcome.clone()))
}

async fn classification(api: &Api, owner: Caller, id: Uuid) -> String {
    api.get_test_as(owner, id).await.json()["classification"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn job_row(api: &Api, version: Uuid) -> (String, Option<String>, Vec<String>, bool) {
    sqlx::query_as(
        "SELECT state, code, needs_check, applied_at IS NOT NULL FROM classify_jobs WHERE version_id = $1",
    )
    .bind(version)
    .fetch_one(&api.db.pool)
    .await
    .unwrap()
}

/// How many times the driver asked for the classification of `version`, repeats included.
async fn classify_asks(api: &Api, ai: &ScriptedAiMedia, version: Uuid) -> usize {
    let row: Uuid = sqlx::query_scalar("SELECT id FROM classify_jobs WHERE version_id = $1")
        .bind(version)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    let key = content::domain::classify::idempotency_key(row);
    ai.asked_keys()
        .into_iter()
        .filter(|asked| *asked == key)
        .count()
}

fn classify_jobs_of(ai: &ScriptedAiMedia) -> Vec<(Uuid, content::ai_media::NewJob)> {
    ai.created()
        .into_iter()
        .filter(|(_, job)| job.kind == "import.classify")
        .collect()
}

async fn ai_rows(api: &Api, test: Uuid) -> Vec<(String, i16, i16, String)> {
    sqlx::query_as(
        "SELECT field, part, first_question, value FROM test_labels \
         WHERE test_id = $1 AND source = 'ai' ORDER BY field, part, first_question",
    )
    .bind(test)
    .fetch_all(&api.db.pool)
    .await
    .unwrap()
}

fn full_output() -> Value {
    json!({
        "version_id": Uuid::nil(), "taxonomy_version": 1, "min_confidence": 0.7,
        "topic": {"value": "education", "confidence": 0.92},
        "parts": [{"part": 1,
                   "context": {"value": "social_dialogue", "confidence": 0.95},
                   "accent": {"value": "british", "confidence": 0.8}}],
        "groups": [{"group": 1, "question_type": {"value": "form_completion", "confidence": 0.9}},
                   {"group": 2, "question_type": {"value": "table_completion", "confidence": 0.8}}],
        "skipped_user_set": 0
    })
}

fn keys_of(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                found.push(key.clone());
                keys_of(inner, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| keys_of(item, found)),
        _ => {}
    }
}

#[tokio::test]
async fn f01_r10_classify_job_is_asked_after_complete_only_for_listening() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let finished = finish(&api, owner, true).await;
    let ai = scripted(Scripted::Hang);
    let driver = api.driver_with(ai.clone());
    driver.drive_once().await.unwrap();
    driver.drive_once().await.unwrap();

    let jobs = classify_jobs_of(&ai);
    assert_eq!(jobs.len(), 1, "one job, and none for Reading");
    let (_, job) = &jobs[0];
    assert_eq!(job.resource_type, "version");
    assert_eq!(job.resource_id, finished.version_id);
    assert_eq!(job.user_id, owner.user_id);
    assert_eq!(
        job.input,
        json!({"version_id": finished.version_id, "skill": "listening"})
    );
    assert_eq!(job.dedupe_key, format!("classify:{}", finished.version_id));
    assert_eq!(job.priority(), "minutes");
    assert_eq!(
        classify_asks(&api, &ai, finished.version_id).await,
        1,
        "the second pass does not ask again"
    );
    assert_eq!(api.db.count("SELECT count(*) FROM classify_jobs").await, 1);
    let (state, ..) = job_row(&api, finished.version_id).await;
    assert_eq!(state, "waiting");

    let again = api
        .complete_import(owner, finished.import, true, Uuid::now_v7())
        .await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(api.db.count("SELECT count(*) FROM classify_jobs").await, 1);
}

#[tokio::test]
async fn f01_r10_without_ai_media_the_test_shows_pending() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let finished = finish(&api, owner, false).await;
    let (state, ..) = job_row(&api, finished.version_id).await;
    assert_eq!(state, "new");
    let test = api.get_test_as(owner, finished.test_id).await.json();
    assert_eq!(test["classification"], "pending");
    assert!(
        test["labels"]
            .as_array()
            .unwrap()
            .contains(&json!("classifying"))
    );
}

#[tokio::test]
async fn f01_r10_classify_material_matches_the_wire_shape() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let finished = finish(&api, owner, false).await;
    api.put_label(finished.test_id, "topic", 0, 0, "user", "education")
        .await;
    api.put_label(
        finished.test_id,
        "context",
        1,
        0,
        "user",
        "academic_lecture",
    )
    .await;
    api.put_label(finished.test_id, "accent", 1, 0, "ai", "american")
        .await;
    api.put_label(
        finished.test_id,
        "question_type",
        0,
        11,
        "user",
        "map_labelling",
    )
    .await;
    api.put_label(finished.test_id, "question_type", 0, 21, "ai", "matching")
        .await;
    let ai = scripted(Scripted::Hang);
    api.driver_with(ai.clone()).drive_once().await.unwrap();
    let job = classify_jobs_of(&ai)[0].0;

    let path = format!(
        "/internal/v1/versions/{}/material?purpose=classify&skill=listening&job_id={job}",
        finished.version_id
    );
    let reply = api.send(api.as_service(get(&path), "ai-media")).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.header("cache-control").as_deref(), Some("no-store"));
    let body = reply.json();
    let mut top: Vec<&String> = body.as_object().unwrap().keys().collect();
    top.sort();
    assert_eq!(
        top,
        [
            "groups",
            "parts",
            "skill",
            "title",
            "user_labels",
            "version_id"
        ]
    );
    assert_eq!(body["version_id"], finished.version_id.to_string());
    assert_eq!(body["skill"], "listening");
    assert_eq!(body["title"], Value::Null);
    assert_eq!(body["user_labels"], json!({"topic": "education"}));
    let part1 = &body["parts"][0];
    assert_eq!(part1["part"], 1);
    assert_eq!(
        part1["user_labels"],
        json!({"context": "academic_lecture", "accent": null}),
        "an AI label is never sent back"
    );
    assert_eq!(
        part1["sentences"],
        json!([
            {"index": 0, "text": "The library opens at nine."},
            {"index": 1, "text": "Bring your card."}
        ])
    );
    assert!(body["parts"].as_array().unwrap().len() <= 4);
    let groups = body["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 4);
    assert_eq!(groups[0]["group"], 1);
    assert_eq!(groups[0]["first_number"], 1);
    assert_eq!(groups[0]["last_number"], 10);
    assert_eq!(groups[0]["instruction"], "Write ONE WORD.");
    assert_eq!(groups[0]["user_label"], Value::Null);
    assert_eq!(
        groups[0]["samples"],
        json!(["Question 1", "Question 2", "Question 3"])
    );
    assert_eq!(groups[1]["user_label"], "map_labelling");
    assert_eq!(
        groups[2]["user_label"],
        Value::Null,
        "an AI label is not a user label"
    );
    let mut names: Vec<&String> = groups[0].as_object().unwrap().keys().collect();
    names.sort();
    assert_eq!(
        names,
        [
            "first_number",
            "group",
            "instruction",
            "last_number",
            "part",
            "samples",
            "user_label"
        ]
    );

    let mut keys = Vec::new();
    keys_of(&body, &mut keys);
    for forbidden in [
        "answer", "answers", "accepted", "evidence", "options", "key", "correct", "letter", "note",
    ] {
        assert!(
            !keys.iter().any(|key| key == forbidden),
            "{forbidden} is in the material"
        );
    }
    assert!(!reply.text().contains("ZEBRA"), "no answer text anywhere");
}

#[tokio::test]
async fn f01_r10_classify_material_refuses_the_wrong_caller_and_job() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let first = finish(&api, owner, false).await;
    let second = finish(&api, owner, false).await;
    let ai = scripted(Scripted::Hang);
    api.driver_with(ai.clone()).drive_once().await.unwrap();
    assert_eq!(classify_jobs_of(&ai).len(), 2);
    let job_of = |version: Uuid| {
        classify_jobs_of(&ai)
            .into_iter()
            .find(|(_, job)| job.resource_id == version)
            .unwrap()
            .0
    };
    let first_job = job_of(first.version_id);
    let second_job = job_of(second.version_id);
    let url =
        |version: Uuid, extra: &str| format!("/internal/v1/versions/{version}/material?{extra}");
    let ok_query = |job: Uuid| format!("purpose=classify&skill=listening&job_id={job}");
    let call = |issuer: &'static str, path: String| {
        let api = &api;
        async move { api.send(api.as_service(get(&path), issuer)).await }
    };

    let learning = call("learning", url(first.version_id, &ok_query(first_job))).await;
    assert_eq!(learning.status, 403);
    let random = call("ai-media", url(first.version_id, &ok_query(Uuid::now_v7()))).await;
    assert_eq!(random.status, 404);
    let other_version = call("ai-media", url(first.version_id, &ok_query(second_job))).await;
    assert_eq!(other_version.status, 404);
    let unknown_version = call("ai-media", url(Uuid::now_v7(), &ok_query(first_job))).await;
    assert_eq!(unknown_version.status, 404);
    assert_eq!(
        random.without_trace()["code"],
        other_version.without_trace()["code"]
    );
    let purpose = call(
        "ai-media",
        url(
            first.version_id,
            &format!("purpose=answer_suggest&skill=listening&job_id={first_job}"),
        ),
    )
    .await;
    assert_eq!(purpose.status, 422);
    assert_eq!(purpose.json()["errors"][0]["field"], "purpose");
    let skill = call(
        "ai-media",
        url(
            first.version_id,
            &format!("purpose=classify&skill=reading&job_id={first_job}"),
        ),
    )
    .await;
    assert_eq!(skill.status, 422);
    assert_eq!(skill.json()["errors"][0]["field"], "skill");
    let missing = call(
        "ai-media",
        url(first.version_id, "purpose=classify&skill=listening"),
    )
    .await;
    assert_eq!(missing.status, 422);
    assert_eq!(missing.json()["errors"][0]["field"], "job_id");
    let user = api
        .send(api.as_user(get(&url(first.version_id, &ok_query(first_job))), owner))
        .await;
    assert_eq!(user.status, 401, "a person cannot read the material");

    let fine = call("ai-media", url(first.version_id, &ok_query(first_job))).await;
    assert_eq!(fine.status, 200, "{}", fine.text());

    assert_eq!(api.delete_test_as(owner, second.test_id).await.status, 204);
    let trashed = call("ai-media", url(second.version_id, &ok_query(second_job))).await;
    assert_eq!(trashed.status, 404);

    sqlx::query(
        "UPDATE classify_jobs SET state = 'done', applied_at = now() WHERE version_id = $1",
    )
    .bind(first.version_id)
    .execute(&api.db.pool)
    .await
    .unwrap();
    let finished = call("ai-media", url(first.version_id, &ok_query(first_job))).await;
    assert_eq!(finished.status, 404);
}

#[tokio::test]
async fn f01_r23_user_label_is_never_overwritten_by_the_ai() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let finished = finish(&api, owner, false).await;
    let set = api
        .patch_test(
            owner,
            finished.test_id,
            &json!({"labels": {"topic": "travel_tourism",
                               "groups": [{"first_question": 11, "question_type": "map_labelling"}]}}),
        )
        .await;
    assert_eq!(set.status, 200, "{}", set.text());
    let user_rows = || async {
        sqlx::query_as::<_, (String, i16, i16, String)>(
            "SELECT field, part, first_question, value FROM test_labels \
             WHERE test_id = $1 AND source = 'user' ORDER BY field, first_question",
        )
        .bind(finished.test_id)
        .fetch_all(&api.db.pool)
        .await
        .unwrap()
    };
    let before = user_rows().await;
    assert_eq!(before.len(), 2);

    let ai = scripted(result_of(full_output(), &[]));
    let driver = api.driver_with(ai.clone());
    driver.drive_once().await.unwrap();
    driver.drive_once().await.unwrap();

    assert_eq!(
        user_rows().await,
        before,
        "the rows of the person are unchanged"
    );
    let rows = ai_rows(&api, finished.test_id).await;
    assert!(
        rows.contains(&("topic".to_owned(), 0, 0, "education".to_owned())),
        "{rows:?}"
    );
    assert!(
        rows.contains(&(
            "question_type".to_owned(),
            0,
            11,
            "table_completion".to_owned()
        )),
        "{rows:?}"
    );
    let body = api.get_test_as(owner, finished.test_id).await.json();
    assert_eq!(
        body["topic"],
        json!({"value": "travel_tourism", "source": "user"})
    );
    let groups = &body["sections"][0]["groups"];
    assert_eq!(
        groups[1]["question_type"],
        json!({"value": "map_labelling", "source": "user"})
    );
    assert_eq!(
        groups[0]["question_type"],
        json!({"value": "form_completion", "source": "ai"})
    );
    assert_eq!(
        body["sections"][0]["parts"][0]["accent"],
        json!({"value": "british", "source": "ai"})
    );
    assert_eq!(body["classification"], "done");

    let cleared = api
        .patch_test(
            owner,
            finished.test_id,
            &json!({"labels": {"topic": null, "groups": [{"first_question": 11, "question_type": null}]}}),
        )
        .await;
    assert_eq!(cleared.status, 200);
    let body = cleared.json();
    assert_eq!(body["topic"], json!({"value": "education", "source": "ai"}));
    assert_eq!(
        body["sections"][0]["groups"][1]["question_type"],
        json!({"value": "table_completion", "source": "ai"})
    );
}

#[tokio::test]
async fn f01_r10_unsure_field_is_needs_check() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let finished = finish(&api, owner, false).await;
    let output = json!({
        "version_id": Uuid::nil(), "taxonomy_version": 1, "min_confidence": 0.7,
        "parts": [{"part": 1,
                   "context": {"value": "martian_talk", "confidence": 0.99},
                   "accent": {"value": "british", "confidence": 0.8}}],
        "groups": [{"group": 1, "question_type": {"value": "true_false_not_given", "confidence": 0.9}}],
        "skipped_user_set": 0
    });
    let ai = scripted(result_of(output, &["topic", "groups[3].question_type"]));
    let driver = api.driver_with(ai);
    driver.drive_once().await.unwrap();
    driver.drive_once().await.unwrap();

    assert_eq!(
        ai_rows(&api, finished.test_id).await,
        [("accent".to_owned(), 1, 0, "british".to_owned())],
        "no row for the unsure topic and the values that are not on the lists"
    );
    let (state, code, needs_check, applied) = job_row(&api, finished.version_id).await;
    assert_eq!((state.as_str(), code, applied), ("done", None, true));
    assert_eq!(
        needs_check,
        [
            "topic",
            "groups[3].question_type",
            "parts[1].context",
            "groups[1].question_type"
        ]
    );
    let body = api.get_test_as(owner, finished.test_id).await.json();
    assert_eq!(body["classification"], "needs_check");
    assert_eq!(
        body["topic"],
        Value::Null,
        "nothing is invented, not even `general`"
    );
    assert_eq!(
        api.db
            .count("SELECT count(*) FROM test_labels WHERE value = 'general'")
            .await,
        0
    );
}

#[tokio::test]
async fn f01_r10_classify_applies_once() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let finished = finish(&api, owner, false).await;
    let ai = scripted(result_of(full_output(), &[]));
    let driver = Arc::new(api.driver_with(ai.clone()));
    driver.drive_once().await.unwrap();
    let (state, ..) = job_row(&api, finished.version_id).await;
    assert_eq!(state, "waiting");
    let (a, b) = {
        let (first, second) = (driver.clone(), driver.clone());
        tokio::join!(first.drive_once(), second.drive_once())
    };
    a.unwrap();
    b.unwrap();
    driver.drive_once().await.unwrap();
    let rows = ai_rows(&api, finished.test_id).await;
    assert_eq!(rows.len(), 5, "{rows:?}");
    let stamps: Vec<Option<time::OffsetDateTime>> =
        sqlx::query_scalar("SELECT applied_at FROM classify_jobs WHERE version_id = $1")
            .bind(finished.version_id)
            .fetch_all(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(stamps.len(), 1);
    let first_stamp = stamps[0].unwrap();
    api.clock.advance(60);
    driver.drive_once().await.unwrap();
    let again: time::OffsetDateTime =
        sqlx::query_scalar("SELECT applied_at FROM classify_jobs WHERE version_id = $1")
            .bind(finished.version_id)
            .fetch_one(&api.db.pool)
            .await
            .unwrap();
    assert_eq!(again, first_stamp, "applied_at is set once");
    assert_eq!(classify_asks(&api, &ai, finished.version_id).await, 1);
}

#[tokio::test]
async fn f01_r10_classify_job_times_out() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let finished = finish(&api, owner, false).await;
    let ai = scripted(Scripted::Hang);
    let driver = api.driver_with(ai);
    driver.drive_once().await.unwrap();
    driver.drive_once().await.unwrap();
    assert_eq!(job_row(&api, finished.version_id).await.0, "waiting");
    api.clock
        .advance(i64::try_from(JOB_WAIT.as_secs()).unwrap() + 1);
    driver.drive_once().await.unwrap();
    let (state, code, _, applied) = job_row(&api, finished.version_id).await;
    assert_eq!(
        (state.as_str(), code.as_deref(), applied),
        ("failed", Some("TIMEOUT"), true)
    );
    assert_eq!(
        classification(&api, owner, finished.test_id).await,
        "needs_check"
    );
    assert_eq!(api.get_test_as(owner, finished.test_id).await.status, 200);
    assert_eq!(
        Api::ids_of(&api.list_tests(owner, "").await),
        [finished.test_id]
    );
    assert!(ai_rows(&api, finished.test_id).await.is_empty());
}

#[tokio::test]
async fn f01_r10_a_result_of_the_wrong_shape_is_needs_check() {
    let api = Api::with_memory().await;
    let owner = Caller::new();
    let wrong_schema = finish(&api, owner, false).await;
    let driver = api.driver_with(scripted(Scripted::Done(JobResult {
        schema: "translate@1".to_owned(),
        output: Some(json!({"topic": {"value": "education"}})),
        warnings: Vec::new(),
    })));
    driver.drive_once().await.unwrap();
    driver.drive_once().await.unwrap();
    let (state, code, ..) = job_row(&api, wrong_schema.version_id).await;
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("failed", Some("NEEDS_CHECK"))
    );

    let empty = finish(&api, owner, false).await;
    let driver = api.driver_with(scripted(Scripted::Done(JobResult {
        schema: "classify@1".to_owned(),
        output: None,
        warnings: vec![ResultWarning {
            path: String::new(),
            code: "NEEDS_CHECK".to_owned(),
        }],
    })));
    driver.drive_once().await.unwrap();
    driver.drive_once().await.unwrap();
    let (state, code, ..) = job_row(&api, empty.version_id).await;
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("failed", Some("NEEDS_CHECK"))
    );
    assert_eq!(
        classification(&api, owner, empty.test_id).await,
        "needs_check"
    );
    assert!(ai_rows(&api, empty.test_id).await.is_empty());
}
