#![cfg(test)]

mod support;

use common::auth::{INTERNAL_AUTH_HEADER, Role};
use support::{Harness, Person, Recorded, delete, get, internal_key, post, put};

const STEP_UP_HEADER: &str = "x-step-up";
const LOCK: &str = "/api/v1/admin/users/0195f000-0000-7000-8000-000000000001/lock";

fn step_up_reached(harness: &Harness, recorded: &Recorded) -> bool {
    let token = recorded
        .header(INTERNAL_AUTH_HEADER)
        .expect("no internal token");
    internal_key()
        .verify(&token, common::events::Clock::now(harness.clock.as_ref()))
        .expect("a bad internal token")
        .step_up
}

#[tokio::test]
async fn f14_r07_admin_routes_need_2fa() {
    let harness = Harness::start().await;
    harness.wait_for_list().await;
    let person = Person::new();
    let paths = [
        "/api/v1/admin/users",
        "/api/v1/admin/content/tests",
        "/api/v1/admin/audit/practice",
        "/api/v1/admin/audit/learning",
        "/api/v1/admin/ai/profiles",
    ];

    let learner = harness.signer.claims(person, vec![Role::Learner]);
    let mut learner_with_mfa = learner.clone();
    learner_with_mfa.mfa = true;
    for path in paths {
        for claims in [&learner, &learner_with_mfa] {
            let token = harness.signer.token_for(claims);
            for request in [get(path), post(path), put(path), delete(path)] {
                let reply = harness.send(request.bearer(&token)).await;
                assert_eq!(reply.assert_problem(403), "FORBIDDEN", "{path}");
            }
        }
        for role in [Role::Moderator, Role::Admin] {
            let token = harness
                .signer
                .token_for(&harness.signer.claims(person, vec![role]));
            let reply = harness.send(get(path).bearer(&token)).await;
            assert_eq!(reply.assert_problem(403), "TWO_FACTOR_REQUIRED", "{path}");
        }
    }
    assert_eq!(harness.counts(), [0; 5]);

    for role in [Role::Moderator, Role::Admin] {
        for path in paths {
            let token = harness.signer.staff_token(person, role);
            let reply = harness.send(get(path).bearer(&token)).await;
            assert_eq!(reply.status, 200, "{path}: {}", reply.text());
        }
    }

    // Everything outside the admin routes stays open to staff who have not set up 2FA yet.
    let fresh_admin = harness
        .signer
        .token_for(&harness.signer.claims(person, vec![Role::Admin]));
    for path in ["/api/v1/me", "/api/v1/auth/2fa"] {
        let reply = harness.send(get(path).bearer(&fresh_admin)).await;
        assert_eq!(reply.status, 200, "{path}: {}", reply.text());
    }
}

#[tokio::test]
async fn f14_r07_step_up_is_bound_and_short() {
    let harness = Harness::start().await;
    harness.wait_for_list().await;
    let person = Person::new();
    let admin = harness.signer.staff_token(person, Role::Admin);
    let step_up = harness.signer.step_up_token(person);

    let confirmed = harness
        .send(post(LOCK).bearer(&admin).header(STEP_UP_HEADER, &step_up))
        .await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.text());
    let recorded = harness.identity.last();
    assert!(step_up_reached(&harness, &recorded));
    assert_eq!(recorded.header(STEP_UP_HEADER), None);

    let other_session = harness.signer.step_up_token(person.other_device());
    let other_user = harness.signer.step_up_token(Person {
        user: Person::new().user,
        ..person
    });
    let mut tampered = step_up.clone();
    tampered.pop();
    tampered.push(if step_up.ends_with('A') { 'B' } else { 'A' });
    for (what, value) in [
        ("another session", other_session.as_str()),
        ("another user", other_user.as_str()),
        ("a changed signature", tampered.as_str()),
        ("an access token", admin.as_str()),
        ("garbage", "not-a-token"),
        ("nothing", ""),
    ] {
        let reply = harness
            .send(post(LOCK).bearer(&admin).header(STEP_UP_HEADER, value))
            .await;
        assert_eq!(reply.status, 200, "{what}: {}", reply.text());
        let recorded = harness.identity.last();
        assert!(!step_up_reached(&harness, &recorded), "{what}");
        assert_eq!(recorded.header(STEP_UP_HEADER), None, "{what}");
    }

    let without = harness.send(post(LOCK).bearer(&admin)).await;
    assert_eq!(without.status, 200, "{}", without.text());
    assert!(!step_up_reached(&harness, &harness.identity.last()));

    // Five minutes later the access token is renewed, the confirmation is not.
    harness.clock.advance(6 * 60);
    let admin = harness.signer.staff_token(person, Role::Admin);
    let reply = harness
        .send(post(LOCK).bearer(&admin).header(STEP_UP_HEADER, &step_up))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert!(!step_up_reached(&harness, &harness.identity.last()));

    let as_access_token = harness
        .send(get("/api/v1/me").bearer(&harness.signer.step_up_token(person)))
        .await;
    assert_eq!(as_access_token.assert_problem(401), "UNAUTHENTICATED");
}

#[tokio::test]
async fn f14_r07_the_step_up_header_is_never_forwarded() {
    let harness = Harness::start().await;
    harness.wait_for_list().await;
    let person = Person::new();
    let step_up = harness.signer.step_up_token(person);
    let requests = [
        post("/api/v1/auth/otp").web(),
        harness.as_person(get("/api/v1/me"), person),
        harness.as_person(get("/api/v1/tests/1"), person),
    ];
    for request in requests {
        let reply = harness.send(request.header("X-Step-Up", &step_up)).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
    }
    for recorded in harness
        .identity
        .requests()
        .into_iter()
        .chain(harness.content.requests())
    {
        assert_eq!(recorded.header(STEP_UP_HEADER), None);
        if recorded.header(INTERNAL_AUTH_HEADER).is_some() {
            assert!(!step_up_reached(&harness, &recorded));
        }
    }
}
