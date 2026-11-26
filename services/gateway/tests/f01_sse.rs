//! Part 3 of the gateway: the event stream.
#![cfg(test)]

mod support;

use std::time::Duration;

use gateway::domain::sse::{Kind, Message, format_id};
use serde_json::{Value, json};
use support::*;
use uuid::Uuid;

const COMPLETED: &str = "ai-media.job.completed.v1";
const QUIET: Duration = Duration::from_millis(250);

fn completed(job: Uuid) -> Value {
    json!({
        "job_id": job,
        "kind": "writing.grade",
        "requested_by": Uuid::now_v7(),
        "resource": {"type": "attempt", "id": "a-1"},
        "result_version": 1,
    })
}

async fn nats_harness() -> (Harness, nats::Broker) {
    let harness = Harness::start_with(Options::healthy().with_nats()).await;
    let broker = harness.broker().await;
    (harness, broker)
}

async fn listen(harness: &Harness, person: Person) -> Stream {
    let stream = harness
        .open_stream(harness.as_person(get("/api/v1/events"), person))
        .await;
    assert_eq!(stream.status, 200);
    stream
}

fn job_of(event: &Event) -> Uuid {
    event.data["job_id"].as_str().unwrap().parse().unwrap()
}

#[tokio::test]
async fn f01_r03_sse_replays_own_events_after_reconnect() {
    let (harness, broker) = nats_harness().await;
    let (a, b) = (Person::new(), Person::new());
    let mut stream_a = listen(&harness, a).await;
    let mut stream_b = listen(&harness, b).await;
    let jobs: Vec<Uuid> = (0..5).map(|_| Uuid::now_v7()).collect();

    broker
        .publish(COMPLETED, Some(a.user), Uuid::now_v7(), &completed(jobs[0]))
        .await;
    let first = stream_a.next_event().await;
    assert_eq!(first.name, "job.completed");
    assert_eq!(job_of(&first), jobs[0]);
    drop(stream_a);

    broker
        .publish(COMPLETED, Some(a.user), Uuid::now_v7(), &completed(jobs[1]))
        .await;
    broker
        .publish(COMPLETED, Some(a.user), Uuid::now_v7(), &completed(jobs[2]))
        .await;
    broker
        .publish(COMPLETED, Some(b.user), Uuid::now_v7(), &completed(jobs[3]))
        .await;

    let mut again = harness
        .open_stream(
            harness
                .as_person(get("/api/v1/events"), a)
                .header("last-event-id", &first.id),
        )
        .await;
    assert_eq!(again.status, 200);
    let second = again.next_event().await;
    let third = again.next_event().await;
    assert_eq!((job_of(&second), job_of(&third)), (jobs[1], jobs[2]));
    broker
        .publish(COMPLETED, Some(a.user), Uuid::now_v7(), &completed(jobs[4]))
        .await;
    let last = again.next_event().await;
    assert_eq!(job_of(&last), jobs[4], "the event of B never reaches A");

    let for_b = stream_b.next_event().await;
    assert_eq!(job_of(&for_b), jobs[3]);
    assert!(stream_b.stays_quiet(QUIET).await, "B gets nothing of A");
}

#[tokio::test]
async fn f01_r03_sse_same_event_twice_is_one_frame() {
    let (harness, broker) = nats_harness().await;
    let person = Person::new();
    let mut stream = listen(&harness, person).await;
    let (job, event_id) = (Uuid::now_v7(), Uuid::now_v7());
    broker
        .publish(COMPLETED, Some(person.user), event_id, &completed(job))
        .await;
    broker
        .publish(COMPLETED, Some(person.user), event_id, &completed(job))
        .await;
    let marker = Uuid::now_v7();
    broker
        .publish(
            COMPLETED,
            Some(person.user),
            Uuid::now_v7(),
            &completed(marker),
        )
        .await;
    assert_eq!(job_of(&stream.next_event().await), job);
    assert_eq!(
        job_of(&stream.next_event().await),
        marker,
        "the second delivery made no frame"
    );
}

#[tokio::test]
async fn f01_r03_sse_event_mapping() {
    let (logs, _guard) = logs::capture();
    let (harness, broker) = nats_harness().await;
    let person = Person::new();
    let mut stream = listen(&harness, person).await;
    let resource = json!({"type": "import", "id": "i-1"});
    let job = Uuid::now_v7();
    let user = Some(person.user);

    broker
        .publish(
            COMPLETED,
            user,
            Uuid::now_v7(),
            &json!({"job_id": job, "kind": "import.ocr", "requested_by": "x", "essay": "ESSAY-MARKER",
                "resource": resource, "result_version": 2}),
        )
        .await;
    broker
        .publish(
            "ai-media.job.failed.v1",
            user,
            Uuid::now_v7(),
            &json!({"job_id": job, "kind": "writing.grade", "code": "PROVIDER_DOWN", "retryable": true,
                "resource": resource, "transcript": "TRANSCRIPT-MARKER"}),
        )
        .await;
    broker
        .publish(
            "ai-media.job.progressed.v1",
            user,
            Uuid::now_v7(),
            &json!({"job_id": job, "kind": "import.ocr", "progress": 0.5}),
        )
        .await;
    broker
        .publish(
            "ai-media.job.progressed.v1",
            user,
            Uuid::now_v7(),
            &json!({"job_id": job, "kind": "writing.grade", "progress": 0.5, "answers": "ANSWER-MARKER"}),
        )
        .await;
    broker
        .publish(
            "content.import.progressed.v1",
            None,
            Uuid::now_v7(),
            &json!({"import_id": job, "step": "ocr", "status": "running", "progress": 3}),
        )
        .await;
    broker
        .publish(
            "content.import.progressed.v1",
            user,
            Uuid::now_v7(),
            &json!({"import_id": job, "step": "ocr", "status": "running", "progress": 3, "key": "KEY-MARKER"}),
        )
        .await;
    broker
        .publish(
            "identity.session.revoked.v1",
            user,
            Uuid::now_v7(),
            &json!({"user_id": person.user, "session_id": person.session, "device_id": person.device}),
        )
        .await;

    let completed_event = stream.next_event().await;
    assert_eq!(completed_event.name, "job.completed");
    assert_eq!(
        completed_event.data,
        json!({"job_id": job, "kind": "import.ocr", "resource": resource})
    );
    let failed = stream.next_event().await;
    assert_eq!(failed.name, "job.failed");
    assert_eq!(
        failed.data,
        json!({"job_id": job, "kind": "writing.grade", "code": "PROVIDER_DOWN", "resource": resource})
    );
    let progressed = stream.next_event().await;
    assert_eq!(progressed.name, "job.progressed");
    assert_eq!(
        progressed.data,
        json!({"job_id": job, "kind": "writing.grade", "progress": 0.5}),
        "the import job was dropped, so this is the next one"
    );
    let import = stream.next_event().await;
    assert_eq!(import.name, "import.updated");
    assert_eq!(
        import.data,
        json!({"import_id": job, "step": "ocr", "status": "running"})
    );
    let revoked = stream.next_event().await;
    assert_eq!(revoked.name, "session.revoked");
    assert_eq!(revoked.data, json!({}));
    assert!(
        stream.is_closed().await,
        "the stream of a revoked session ends"
    );

    let text = logs.text();
    for marker in [
        "ESSAY-MARKER",
        "TRANSCRIPT-MARKER",
        "ANSWER-MARKER",
        "KEY-MARKER",
    ] {
        assert!(!text.contains(marker), "{marker} reached the log");
    }
    assert!(
        text.contains("an event without a user was dropped"),
        "a WARN was expected:\n{text}"
    );
}

#[tokio::test]
async fn f01_r03_sse_other_epoch_replays_nothing() {
    let (harness, broker) = nats_harness().await;
    let person = Person::new();
    let mut live = listen(&harness, person).await;
    broker
        .publish(
            COMPLETED,
            Some(person.user),
            Uuid::now_v7(),
            &completed(Uuid::now_v7()),
        )
        .await;
    live.next_event().await;
    let epoch = harness.app.state().hub.epoch();

    for last in [
        format!("{}-0", epoch + 1),
        "garbage".to_owned(),
        String::new(),
        "1-2-3".to_owned(),
    ] {
        let mut stream = harness
            .open_stream(
                harness
                    .as_person(get("/api/v1/events"), person)
                    .header("last-event-id", &last),
            )
            .await;
        assert_eq!(stream.status, 200, "Last-Event-ID {last:?}");
        assert!(
            stream.stays_quiet(QUIET).await,
            "Last-Event-ID {last:?} replayed something"
        );
        let fresh = Uuid::now_v7();
        broker
            .publish(
                COMPLETED,
                Some(person.user),
                Uuid::now_v7(),
                &completed(fresh),
            )
            .await;
        assert_eq!(job_of(&stream.next_event().await), fresh);
        assert_eq!(job_of(&live.next_event().await), fresh);
    }
}

fn message(job: Uuid) -> Message {
    Message {
        name: "job.completed",
        data: json!({"job_id": job, "kind": "k", "resource": {"type": "t", "id": "i"}}),
        session: None,
    }
}

#[tokio::test]
async fn f01_r03_sse_replay_window_and_caps() {
    let harness = Harness::start().await;
    let hub = harness.app.state().hub.clone();
    let epoch = hub.epoch();
    let person = Person::new();
    let from_start = |person: Person| {
        harness
            .as_person(get("/api/v1/events"), person)
            .header("last-event-id", &format_id(epoch, 0))
    };

    let (old, recent) = (Uuid::now_v7(), Uuid::now_v7());
    hub.publish(person.user, Uuid::now_v7(), &message(old));
    harness.clock.advance(16 * 60);
    hub.publish(person.user, Uuid::now_v7(), &message(recent));
    let mut stream = harness.open_stream(from_start(person)).await;
    assert_eq!(job_of(&stream.next_event().await), recent);
    assert!(
        stream.stays_quiet(QUIET).await,
        "the old event is past the window"
    );
    drop(stream);

    let crowded = Person::new();
    let jobs: Vec<Uuid> = (0..201).map(|_| Uuid::now_v7()).collect();
    for job in &jobs {
        hub.publish(crowded.user, Uuid::now_v7(), &message(*job));
    }
    let mut stream = harness.open_stream(from_start(crowded)).await;
    assert_eq!(
        job_of(&stream.next_event().await),
        jobs[1],
        "the oldest was dropped"
    );
    for job in &jobs[2..] {
        assert_eq!(job_of(&stream.next_event().await), *job);
    }
    drop(stream);

    let many = Person::new();
    let mut open = Vec::new();
    for _ in 0..5 {
        open.push(
            listen(
                &harness,
                Person {
                    session: Uuid::now_v7(),
                    ..many
                },
            )
            .await,
        );
    }
    let sixth = harness
        .send(harness.as_person(get("/api/v1/events"), many.other_device()))
        .await;
    assert_eq!(sixth.assert_problem(429), "TOO_MANY_STREAMS");
    open.pop();
    eventually("a closed stream frees its slot", || async {
        harness
            .open_stream(harness.as_person(get("/api/v1/events"), many.other_device()))
            .await
            .status
            == 200
    })
    .await;
}

#[tokio::test]
async fn f13_r01_session_revoked_reaches_only_that_session() {
    let (harness, broker) = nats_harness().await;
    let device_a = Person::new();
    let device_b = device_a.other_device();
    let mut stream_a = listen(&harness, device_a).await;
    let mut stream_b = listen(&harness, device_b).await;
    broker
        .publish(
            "identity.session.revoked.v1",
            Some(device_b.user),
            Uuid::now_v7(),
            &json!({"user_id": device_b.user, "session_id": device_b.session, "device_id": device_b.device}),
        )
        .await;
    let event = stream_b.next_event().await;
    assert_eq!(event.name, "session.revoked");
    assert!(stream_b.is_closed().await);

    let job = Uuid::now_v7();
    broker
        .publish(
            COMPLETED,
            Some(device_a.user),
            Uuid::now_v7(),
            &completed(job),
        )
        .await;
    let next = stream_a.next_event().await;
    assert_eq!(
        (next.name.as_str(), job_of(&next)),
        ("job.completed", job),
        "device A saw nothing of the revocation and stays open"
    );
}

#[tokio::test]
async fn f01_r03_sse_needs_a_token_and_sends_heartbeats() {
    let harness = Harness::start_with(Options::healthy().with(|config| {
        config.sse.heartbeat = Duration::from_millis(40);
    }))
    .await;
    let denied = harness.send(get("/api/v1/events")).await;
    assert_eq!(denied.assert_problem(401), "UNAUTHENTICATED");

    let person = Person::new();
    let mut stream = harness
        .open_stream(get("/api/v1/events").cookie("ielts_at", &harness.signer.token(person)))
        .await;
    assert_eq!(stream.status, 200);
    assert_eq!(
        stream.header("content-type").as_deref(),
        Some("text/event-stream")
    );
    assert_eq!(stream.header("cache-control").as_deref(), Some("no-store"));
    assert_eq!(stream.header("x-accel-buffering").as_deref(), Some("no"));
    for _ in 0..3 {
        match stream.next_piece(WAIT).await {
            Piece::Comment(text) => assert_eq!(text, ": keep-alive"),
            _ => panic!("expected a heartbeat"),
        }
    }
    let wrong_method = harness.send(post("/api/v1/events").web()).await;
    assert_eq!(wrong_method.assert_problem(405), "METHOD_NOT_ALLOWED");
}

#[tokio::test]
async fn f01_r03_sse_slow_client_is_cut_not_blocking() {
    let harness = Harness::start_with(Options::healthy().with(|config| {
        config.sse.queue = 4;
        config.sse.events_per_user = 4;
    }))
    .await;
    let hub = harness.app.state().hub.clone();
    let (slow, fast) = (Person::new(), Person::new());
    let slow_stream = hub.open(slow.user, slow.session, None).unwrap();
    let mut fast_stream = hub.open(fast.user, fast.session, None).unwrap();
    let reader = tokio::spawn(async move {
        let mut seen = 0;
        while seen < 1000 {
            if fast_stream.frames.recv().await.is_none() {
                break;
            }
            seen += 1;
        }
        seen
    });
    for _ in 0..1000 {
        hub.publish(slow.user, Uuid::now_v7(), &message(Uuid::now_v7()));
        hub.publish(fast.user, Uuid::now_v7(), &message(Uuid::now_v7()));
        tokio::task::yield_now().await;
    }
    assert_eq!(
        reader.await.unwrap(),
        1000,
        "the fast reader missed nothing"
    );
    assert_eq!(hub.stream_count(slow.user), 0, "the slow stream was cut");
    let mut slow_stream = slow_stream;
    let mut queued = 0;
    while slow_stream.frames.recv().await.is_some() {
        queued += 1;
    }
    assert_eq!(queued, 4, "only what fitted in the queue was kept");
}

#[tokio::test]
async fn f01_r03_the_kinds_cover_every_documented_subject() {
    let subjects: Vec<&str> = Kind::ALL.iter().map(|kind| kind.subject()).collect();
    assert_eq!(
        subjects,
        [
            "ai-media.job.completed.v1",
            "ai-media.job.failed.v1",
            "ai-media.job.progressed.v1",
            "content.import.progressed.v1",
            "identity.session.revoked.v1",
        ]
    );
}
