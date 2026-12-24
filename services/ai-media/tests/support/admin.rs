//! Helpers for the tests of the admin calls: signed admins, the walk through the steps, the
//! server command and a handler that records which profile it was given.

use std::sync::{Arc, Mutex};

use ai_media::domain::codes::{JobCode, JobError};
use ai_media::domain::output::{JobMeta, JobOutput};
use ai_media::profile_cli;
use ai_media::worker::JobHandler;
use common::auth::{InternalClaims, Role};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Api, Caller, FnHandler, Reply, Req, get, job_body, post, put};

pub const ACTIVATED: &str = "ai-media.profile.activated.v1";
pub const TASKS: &str = "/api/v1/admin/ai/tasks";
pub const CANDIDATE_MODEL: &str = "candidate-model";

impl Api {
    /// The request as the gateway would sign it for a person with these roles.
    pub fn signed(&self, request: Req, caller: Caller, roles: Vec<Role>, step_up: bool) -> Req {
        let mut claims =
            InternalClaims::for_service("gateway", &Uuid::now_v7().to_string(), self.now())
                .with_user(
                    caller.user_id,
                    caller.session_id,
                    caller.device_id,
                    roles,
                    vec![],
                );
        if step_up {
            claims = claims.with_step_up();
        }
        request.header("X-Internal-Auth", &self.internal_key.sign(&claims).unwrap())
    }
}

/// An administrator who has just confirmed again.
#[derive(Clone, Copy)]
pub struct Admin<'a> {
    pub api: &'a Api,
    pub caller: Caller,
}

impl<'a> Admin<'a> {
    pub fn new(api: &'a Api) -> Self {
        Self {
            api,
            caller: Caller::new(),
        }
    }

    pub async fn get(&self, path: &str) -> Reply {
        let request = self
            .api
            .signed(get(path), self.caller, vec![Role::Admin], true);
        self.api.send(request).await
    }

    pub async fn send_with_key(&self, request: Req, key: Uuid, body: &Value) -> Reply {
        let request = self.api.signed(
            request.key(key).json(body),
            self.caller,
            vec![Role::Admin],
            true,
        );
        self.api.send(request).await
    }

    pub async fn post(&self, path: &str, body: &Value) -> Reply {
        self.send_with_key(post(path), Uuid::now_v7(), body).await
    }

    pub async fn put(&self, path: &str, body: &Value) -> Reply {
        self.send_with_key(put(path), Uuid::now_v7(), body).await
    }

    pub async fn draft(&self, task: &str, model: &str) -> u64 {
        let reply = self.post(&profiles_path(task), &draft_body(model)).await;
        assert_eq!(reply.status, 201, "{}", reply.text());
        reply.json()["version"].as_u64().unwrap()
    }

    pub async fn advance(&self, task: &str, version: u64, body: &Value) -> Reply {
        self.post(&advance_path(task, version), body).await
    }

    /// Walks a draft, or a version already on the way, up to `stage`.
    pub async fn walk(&self, task: &str, version: u64, stage: &str) {
        self.walk_with(task, version, stage, &json!({})).await;
    }

    /// Like [`Admin::walk`], with the extra fields (`percent`, `shadow_limit`) on every step.
    pub async fn walk_with(&self, task: &str, version: u64, stage: &str, extra: &Value) {
        loop {
            let now = self.stage(task, version).await;
            if now == stage {
                return;
            }
            let mut body = extra.clone();
            body["expected_stage"] = json!(now);
            if now == "canary" {
                body["confirm"] = json!(task);
            }
            let reply = self.advance(task, version, &body).await;
            assert_eq!(reply.status, 200, "from {now}: {}", reply.text());
        }
    }

    pub async fn version(&self, task: &str, version: u64) -> Value {
        let reply = self.get(&profiles_path(task)).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        reply.json()["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["version"] == version)
            .cloned()
            .unwrap_or_else(|| panic!("no version {version} of {task}"))
    }

    pub async fn stage(&self, task: &str, version: u64) -> String {
        self.version(task, version).await["stage"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub async fn task(&self, task: &str) -> Value {
        let reply = self.get(TASKS).await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        reply.json()["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["task"] == task)
            .cloned()
            .unwrap_or_else(|| panic!("no task {task}"))
    }

    pub async fn active_version(&self, task: &str) -> u64 {
        self.task(task).await["active"]["version"].as_u64().unwrap()
    }
}

pub fn profiles_path(task: &str) -> String {
    format!("{TASKS}/{task}/profiles")
}

pub fn advance_path(task: &str, version: u64) -> String {
    format!("{TASKS}/{task}/profiles/{version}/advance")
}

pub fn discard_path(task: &str, version: u64) -> String {
    format!("{TASKS}/{task}/profiles/{version}/discard")
}

pub fn impact_path(task: &str, version: u64) -> String {
    format!("{TASKS}/{task}/profiles/{version}/impact")
}

pub fn rollback_path(task: &str) -> String {
    format!("{TASKS}/{task}/rollback")
}

pub fn fallback_path(task: &str) -> String {
    format!("{TASKS}/{task}/fallback")
}

pub fn draft_body(model: &str) -> Value {
    json!({"provider": "fake", "model": model, "prompt_version": 1, "mode": "now"})
}

/// Runs the server command and gives back the exit code and both outputs.
pub async fn cli(api: &Api, args: &[&str]) -> (u8, String, String) {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = profile_cli::run_on(&api.db.pool, &args, &|_| None, &mut out, &mut err).await;
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

/// What each run of a job was given: job id, model of the profile.
pub type Seen = Arc<Mutex<Vec<(Uuid, String)>>>;

pub fn models_of(seen: &Seen, id: Uuid) -> Vec<String> {
    seen.lock()
        .unwrap()
        .iter()
        .filter(|row| row.0 == id)
        .map(|row| row.1.clone())
        .collect()
}

/// A handler that records the model it was given and fails with `error` when the model is one
/// of `failing`.
pub fn scripted(seen: Seen, failing: &[&str], error: JobError) -> Arc<dyn JobHandler> {
    let failing: Vec<String> = failing.iter().map(|model| (*model).to_owned()).collect();
    FnHandler::of(move |context| {
        let seen = seen.clone();
        let failing = failing.clone();
        async move {
            let profile = context.profile.clone().unwrap();
            seen.lock()
                .unwrap()
                .push((context.id, profile.model.clone()));
            if failing.contains(&profile.model) {
                return Err(error);
            }
            let mut meta = JobMeta::new("fake", &profile.model, Some(1), "fake", context.attempt);
            meta.input_tokens = 100;
            meta.output_tokens = 20;
            Ok(JobOutput {
                schema: "test@1".to_owned(),
                meta,
                output: Some(json!({"answer": "same"})),
                warnings: Vec::new(),
            })
        }
    })
}

pub fn succeeding(seen: Seen) -> Arc<dyn JobHandler> {
    scripted(seen, &[], JobError::retryable(JobCode::Internal))
}

/// Accepts one job of the kind, for the user when there is one.
pub async fn accept(api: &Api, kind: &str, user: Option<Uuid>) -> Uuid {
    api.create_ok_with(&job_body(kind, user)).await
}
