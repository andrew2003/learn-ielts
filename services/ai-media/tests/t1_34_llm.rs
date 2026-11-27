#![cfg(test)]

mod support;

use std::sync::Arc;

use ai_media::adapters::claude::ClaudeSettings;
use ai_media::adapters::fake::{FakeLlm, ScriptedLlm};
use ai_media::adapters::llm::{LlmClient, LlmPart, LlmReply, LlmRequest};
use ai_media::adapters::structured::call_structured;
use ai_media::adapters::stt::{SttOptions, words_for};
use ai_media::adapters::whisper_local::WhisperSettings;
use ai_media::adapters::{AdapterError, AdapterFactory, AdapterSet, LiveSettings, Mode};
use ai_media::domain::codes::{JobCode, JobError, ProviderError};
use ai_media::domain::profile::{Profile, Profiles};
use ai_media::domain::shape::{Field, Shape};
use ai_media::worker::JobHandler;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use support::{Api, Counter, FnHandler, registry_of};
use uuid::Uuid;

const KIND: &str = "import.ocr";

fn shape() -> Shape {
    Shape::Object(vec![
        Field::required("title", Shape::Str { max_len: 20 }),
        Field::required("n", Shape::Int { min: 1, max: 40 }),
    ])
}

fn llm_handler(adapters: Arc<AdapterSet>) -> Arc<dyn JobHandler> {
    FnHandler::of(move |context| {
        let adapters = adapters.clone();
        async move {
            let profile = context
                .profile
                .clone()
                .ok_or(JobError::permanent(JobCode::Internal))?;
            let client = adapters.llm_for(&profile)?;
            let request = LlmRequest::new(
                &profile.model,
                "system text",
                vec![LlmPart::Text("user text".to_owned())],
                100,
            );
            let reply = call_structured(
                client.as_ref(),
                request,
                &shape(),
                &profile,
                context.attempt,
            )
            .await?;
            Ok(reply.into_job_output("test@1"))
        }
    })
}

/// A factory that must never be asked for anything.
#[derive(Clone, Default)]
struct NeverFactory(Counter);

impl AdapterFactory for NeverFactory {
    fn claude(&self, _: &ClaudeSettings) -> Result<Arc<dyn LlmClient>, AdapterError> {
        self.0.hit();
        Err(AdapterError::HttpClient)
    }

    fn whisper(
        &self,
        _: &WhisperSettings,
    ) -> Result<Arc<dyn ai_media::adapters::stt::SttEngine>, AdapterError> {
        self.0.hit();
        Err(AdapterError::NoSttCommand)
    }
}

async fn dump(api: &Api) -> String {
    sqlx::query_scalar(
        "SELECT coalesce((SELECT string_agg(t::text, ' ') FROM jobs t), '') || \
                coalesce((SELECT string_agg(t::text, ' ') FROM job_results t), '') || \
                coalesce((SELECT string_agg(t::text, ' ') FROM job_attempts t), '') || \
                coalesce((SELECT string_agg(t::text, ' ') FROM outbox_events t), '')",
    )
    .fetch_one(&api.db.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn f14_r03_fake_mode_runs_the_whole_flow_without_network_or_child_process() {
    let factory = NeverFactory::default();
    let adapters =
        Arc::new(AdapterSet::build(Mode::Fake, &LiveSettings::default(), &factory).unwrap());
    assert_eq!(factory.0.get(), 0);
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let stt_job = api.create_ok("stt.words", None).await;
    let stt_adapters = adapters.clone();
    let stt = FnHandler::of(move |context| {
        let adapters = stt_adapters.clone();
        async move {
            let profile = context.profile.clone().unwrap();
            assert_eq!(profile.provider, "whisper_local");
            let engine = adapters.stt_for(&profile)?;
            let options = SttOptions {
                language: "en".to_owned(),
                model: profile.model.clone(),
            };
            let transcript = words_for(
                engine.as_ref(),
                std::path::Path::new("/nonexistent/audio.wav"),
                &options,
            )
            .await?;
            let mut done = support::output("stt");
            done.meta.provider = engine.provider().to_owned();
            done.output =
                Some(json!({"words": transcript.words.len(), "provider": transcript.provider}));
            Ok(done)
        }
    });
    let registry = registry_of(KIND, llm_handler(adapters)).with("stt.words", stt);
    let worker = api.worker(registry);
    assert_eq!(api.drain(&worker).await, 2);
    let result = api.result("content", id).await;
    assert_eq!(result.status, 200, "{}", result.text());
    let body = result.json();
    assert_eq!(body["meta"]["provider"], "fake");
    assert_eq!(body["meta"]["account"], "fake");
    assert_eq!(body["meta"]["model"], "fake-llm");
    assert_eq!(body["output"], json!({"title": "", "n": 1}));
    let stt_result = api.result("content", stt_job).await.json();
    assert_eq!(stt_result["meta"]["provider"], "fake");
    assert_eq!(stt_result["output"]["words"], 9);
    assert_eq!(stt_result["output"]["provider"], "fake");
    assert_eq!(factory.0.get(), 0);
}

struct Named(&'static str, ScriptedLlm);

impl LlmClient for Named {
    fn provider(&self) -> &'static str {
        self.0
    }

    fn account(&self) -> &'static str {
        "env"
    }

    fn complete<'a>(
        &'a self,
        request: &'a LlmRequest,
    ) -> BoxFuture<'a, Result<LlmReply, ProviderError>> {
        self.1.complete(request)
    }
}

struct FakeClaudeFactory;

impl AdapterFactory for FakeClaudeFactory {
    fn claude(&self, _: &ClaudeSettings) -> Result<Arc<dyn LlmClient>, AdapterError> {
        let good = json!({"title": "from claude", "n": 7}).to_string();
        Ok(Arc::new(Named(
            "claude",
            ScriptedLlm::new(vec![Ok(good.clone()), Ok(good)]),
        )))
    }

    fn whisper(
        &self,
        _: &WhisperSettings,
    ) -> Result<Arc<dyn ai_media::adapters::stt::SttEngine>, AdapterError> {
        Ok(Arc::new(ai_media::adapters::stt::FakeStt))
    }
}

fn profile(version: u32, provider: &str, model: &str, prompt_version: u32) -> Profile {
    let mut profile = Profile::built_in(KIND, ai_media::domain::kinds::Capability::Llm).unwrap();
    profile.version = version;
    profile.provider = provider.to_owned();
    profile.model = model.to_owned();
    profile.prompt_version = prompt_version;
    profile
}

#[tokio::test]
async fn f14_r03_job_keeps_the_profile_it_was_accepted_with() {
    let api = Api::with_profiles(Profiles::empty()).await;
    api.activate(profile(1, "claude", "model-one", 1)).await;
    let live = LiveSettings {
        claude: Some(ClaudeSettings {
            api_key: ai_media::secret::Secret::new("k".to_owned()),
            base_url: "http://127.0.0.1:1".to_owned(),
            timeout: std::time::Duration::from_secs(1),
        }),
        whisper: Some(WhisperSettings {
            command: "x".to_owned(),
            models_dir: "/tmp".into(),
            timeout: std::time::Duration::from_secs(1),
        }),
    };
    let adapters = Arc::new(AdapterSet::build(Mode::Live, &live, &FakeClaudeFactory).unwrap());
    let first = api.create_ok(KIND, None).await;
    api.activate(profile(2, "fake", "model-two", 1)).await;
    let second = api.create_ok(KIND, None).await;
    let worker = api.worker(registry_of(KIND, llm_handler(adapters)));
    assert_eq!(api.drain(&worker).await, 2);
    let one = api.result("content", first).await.json();
    assert_eq!(one["meta"]["provider"], "claude");
    assert_eq!(one["meta"]["model"], "model-one");
    assert_eq!(one["meta"]["prompt_version"], 1);
    assert_eq!(one["output"], json!({"title": "from claude", "n": 7}));
    let two = api.result("content", second).await.json();
    assert_eq!(two["meta"]["provider"], "fake");
    assert_eq!(two["meta"]["model"], "model-two");
    assert_eq!(two["meta"]["prompt_version"], 1);
    let version: i32 = sqlx::query_scalar("SELECT profile_version FROM jobs WHERE id = $1")
        .bind(first)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(version, 1);
    let profile_json: Value = sqlx::query_scalar("SELECT profile FROM jobs WHERE id = $1")
        .bind(first)
        .fetch_one(&api.db.pool)
        .await
        .unwrap();
    assert_eq!(profile_json["model"], "model-one");
}

async fn run_scripted(
    script: Vec<Result<String, ProviderError>>,
) -> (Api, Uuid, Arc<ScriptedLlm>, ai_media::worker::Worker) {
    let api = Api::new().await;
    let id = api.create_ok(KIND, None).await;
    let llm = Arc::new(ScriptedLlm::new(script));
    let adapters = Arc::new(AdapterSet::fake().with_llm(llm.clone()));
    let worker = api.worker(registry_of(KIND, llm_handler(adapters)));
    (api, id, llm, worker)
}

#[tokio::test]
async fn f01_r26_wrong_shape_twice_gives_needs_check_and_the_job_succeeds() {
    let (api, id, llm, worker) = run_scripted(vec![
        Ok("SECRET-MODEL-PROSE here is your answer".to_owned()),
        Ok(json!({"title": "SECRET-MODEL-VALUE", "n": "forty"}).to_string()),
    ])
    .await;
    assert_eq!(api.drain(&worker).await, 1);
    assert_eq!(llm.calls(), 2);
    assert_eq!(api.state_of(id).await, "succeeded");
    let body = api.result("content", id).await.json();
    assert_eq!(body["output"], Value::Null);
    assert_eq!(
        body["warnings"],
        json!([{"path": "", "code": "NEEDS_CHECK"}])
    );
    assert_eq!(body["meta"]["calls"], 2);
    assert_eq!(body["meta"]["input_tokens"], 20);
    assert_eq!(body["meta"]["output_tokens"], 10);
    assert_eq!(
        body["meta"]["issues"],
        json!([{"path": "n", "code": "WRONG_TYPE"}])
    );
    assert!(!dump(&api).await.contains("SECRET-MODEL"));
    let second_request = &llm.requests()[1];
    assert!(second_request.parts.len() > llm.requests()[0].parts.len());
}

#[tokio::test]
async fn f01_r26_wrong_shape_then_right_shape_gives_the_output() {
    let (api, id, llm, worker) = run_scripted(vec![
        Ok("not json".to_owned()),
        Ok("```json\n{\"title\": \"fine\", \"n\": 3, \"extra\": true}\n```".to_owned()),
    ])
    .await;
    api.drain(&worker).await;
    assert_eq!(llm.calls(), 2);
    let body = api.result("content", id).await.json();
    assert_eq!(body["output"], json!({"title": "fine", "n": 3}));
    assert_eq!(body["warnings"], json!([]));
    assert_eq!(body["meta"]["calls"], 2);
    assert_eq!(body["meta"]["input_tokens"], 20);
    assert!(body["meta"].get("issues").is_none());
}

#[tokio::test]
async fn f01_r26_right_shape_at_once_makes_one_call() {
    let (api, id, llm, worker) =
        run_scripted(vec![Ok(json!({"title": "a", "n": 1}).to_string())]).await;
    api.drain(&worker).await;
    assert_eq!(llm.calls(), 1);
    assert_eq!(api.result("content", id).await.json()["meta"]["calls"], 1);
}

#[tokio::test]
async fn f01_r26_provider_error_is_not_a_shape_failure() {
    let (api, id, llm, worker) = run_scripted(vec![
        Err(ProviderError::retryable(JobCode::ProviderUnavailable)),
        Ok(json!({"title": "a", "n": 1}).to_string()),
    ])
    .await;
    assert!(worker.run_once().await.unwrap());
    assert_eq!(llm.calls(), 1);
    assert_eq!(api.state_of(id).await, "queued");
    assert_eq!(
        api.code_of(id).await.as_deref(),
        Some("PROVIDER_UNAVAILABLE")
    );
    assert_eq!(api.db.count("SELECT count(*) FROM job_results").await, 0);
    assert!(worker.run_once().await.unwrap());
    assert_eq!(api.state_of(id).await, "succeeded");
    assert_eq!(
        api.result("content", id).await.json()["meta"]["attempts"],
        2
    );
}

#[tokio::test]
async fn the_fake_model_answers_with_the_smallest_valid_value_and_records_requests() {
    let fake = FakeLlm::new();
    let profile = profile(1, "fake", "m", 1);
    let request = LlmRequest::new("m", "s", vec![LlmPart::Text("t".to_owned())], 10);
    let reply = call_structured(&fake, request, &shape(), &profile, 1)
        .await
        .unwrap();
    assert_eq!(reply.output, Some(json!({"title": "", "n": 1})));
    assert_eq!(reply.meta.calls, 1);
    assert_eq!(fake.requests().len(), 1);
}
