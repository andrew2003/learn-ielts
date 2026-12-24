//! The AI profile of a task: which provider, which model, which prompt version. A job copies the
//! profile when it is accepted ([`ProfileSnapshot`]) and keeps running with that copy.

use std::collections::BTreeMap;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::kinds::{Capability, KINDS, Priority, kind_info};
use super::prompts::prompt_versions;
use super::voices::parse_voices;

pub const PROVIDER_FAKE: &str = "fake";
pub const PROVIDER_CLAUDE: &str = "claude";
pub const PROVIDER_WHISPER_LOCAL: &str = "whisper_local";
pub const STATE_ACTIVE: &str = "active";

const FAKE_LLM_MODEL: &str = "fake-llm";
const FAKE_TTS_MODEL: &str = "fake-tts";
pub const TRAP_MARK_TASK: &str = "import.trap_mark";
pub const ANSWER_SUGGEST_TASK: &str = "import.answer_suggest";
pub const CLASSIFY_TASK: &str = "import.classify";
pub const COLLOCATIONS_TASK: &str = "vocab.collocations";
pub const TTS_TASK: &str = "tts.synthesize";
pub const GRAMMAR_EXERCISES_TASK: &str = "grammar.exercises";
/// The lowest confidence at which a trap mark is kept, when the profile does not say.
pub const DEFAULT_TRAP_MIN_CONFIDENCE: f64 = 0.80;
/// The lowest confidence at which a proposed answer is kept, when the profile does not say.
/// Provisional until the first measurement with a real model.
pub const DEFAULT_ANSWER_MIN_CONFIDENCE: f64 = 0.75;
/// The lowest confidence at which a label of `import.classify` is kept, when the profile does not
/// say. Provisional until the first measurement with a real model.
pub const DEFAULT_CLASSIFY_MIN_CONFIDENCE: f64 = 0.70;
/// The lowest confidence at which a collocation is not marked for a check, when the profile does
/// not say. Provisional until the first measurement with a real model.
pub const DEFAULT_COLLOCATION_MIN_CONFIDENCE: f64 = 0.70;
const TRAP_MIN_CONFIDENCE_RANGE: std::ops::RangeInclusive<f64> = 0.50..=1.00;
const FAKE_DEFAULT_VOICE: &str = "fake-us-1";
const DEFAULT_STT_MODEL: &str = "medium.en";

/// One profile as the file describes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub task: String,
    pub version: u32,
    pub provider: String,
    pub model: String,
    pub params: Map<String, Value>,
    pub prompt_version: u32,
    pub mode: String,
    pub limits: Map<String, Value>,
    pub fallback: Option<String>,
    pub state: String,
}

/// The profile as it was when the job was accepted. Plain data, stored in the job row.
pub type ProfileSnapshot = Profile;

/// A refused profile file. The text names the task and the field and never a value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    #[error("the profile file is not valid JSON (line {line}, column {column})")]
    NotJson { line: usize, column: usize },
    #[error("the profile file must be an object with a `profiles` list")]
    BadShape,
    #[error("profile number {index}: field `{field}` is {problem}")]
    Entry {
        index: usize,
        field: &'static str,
        problem: &'static str,
    },
    #[error("profile for `{task}`: field `{field}` is {problem}")]
    Field {
        task: String,
        field: &'static str,
        problem: &'static str,
    },
    #[error("two active profiles for `{task}`")]
    Duplicate { task: String },
}

impl Profile {
    /// The profile every task gets when nothing was configured: the fake provider, except the
    /// speech to text task, which uses the local Whisper model.
    pub fn built_in(task: &str, capability: Capability) -> Option<Self> {
        let (provider, model) = match capability {
            Capability::Llm => (PROVIDER_FAKE, FAKE_LLM_MODEL),
            Capability::Stt => (PROVIDER_WHISPER_LOCAL, DEFAULT_STT_MODEL),
            Capability::Tts => (PROVIDER_FAKE, FAKE_TTS_MODEL),
            Capability::File | Capability::Compute => return None,
        };
        let params = match capability {
            Capability::Tts => fake_voices(),
            _ => Map::new(),
        };
        Some(Self {
            task: task.to_owned(),
            version: 1,
            provider: provider.to_owned(),
            model: model.to_owned(),
            params,
            prompt_version: latest_prompt_version(task),
            mode: Priority::Now.as_str().to_owned(),
            limits: Map::new(),
            fallback: None,
            state: STATE_ACTIVE.to_owned(),
        })
    }
}

/// The prompt version a built-in profile starts with: the newest one the code knows for tasks
/// that have grown, so a fresh install reads Reading, Writing and Speaking pages too.
fn latest_prompt_version(task: &str) -> u32 {
    prompt_versions(task).iter().copied().max().unwrap_or(1)
}

/// The voices of the fake speech engine: names of the engine, not of a provider.
fn fake_voices() -> Map<String, Value> {
    let voice = |id: &str, name: &str, accent: &str| serde_json::json!({"id": id, "name": name, "accent": accent});
    let mut params = Map::new();
    params.insert("default_voice".to_owned(), FAKE_DEFAULT_VOICE.into());
    params.insert(
        "voices".to_owned(),
        Value::Array(vec![
            voice("fake-uk-1", "British 1", "british"),
            voice("fake-us-1", "American 1", "american"),
            voice("fake-au-1", "Australian 1", "australian"),
        ]),
    );
    params
}

pub const MAX_MODEL_CHARS: usize = 100;
pub const MAX_PARAMS_BYTES: usize = 2048;
pub const MAX_REASON_CHARS: usize = 200;
const MAX_PARAM_KEY_CHARS: usize = 40;
const SECRET_WORDS: [&str; 5] = ["key", "secret", "token", "password", "auth"];

fn param_key_ok(key: &str) -> bool {
    let mut chars = key.chars();
    let shape = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && key.len() <= MAX_PARAM_KEY_CHARS
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    shape && !SECRET_WORDS.iter().any(|word| key.contains(word))
}

/// The rules every profile obeys, whether it comes from the file or from the command. The error
/// names the task and the field and never the value.
pub fn validate(profile: &Profile) -> Result<(), ProfileError> {
    let task = profile.task.as_str();
    let info = kind_info(task)
        .filter(|info| info.capability.needs_profile())
        .ok_or_else(|| field_error(task, "task", "not a task that uses an AI profile"))?;
    if !allowed_providers(info.capability).contains(&profile.provider.as_str()) {
        return Err(field_error(
            task,
            "provider",
            "not allowed for this kind of task",
        ));
    }
    let model_chars = profile.model.chars().count();
    if !(1..=MAX_MODEL_CHARS).contains(&model_chars)
        || profile
            .model
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(field_error(
            task,
            "model",
            "not 1 to 100 characters without spaces",
        ));
    }
    if !prompt_versions(task).contains(&profile.prompt_version) {
        return Err(field_error(
            task,
            "prompt_version",
            "not a version this build knows",
        ));
    }
    if Priority::parse(&profile.mode).is_none() {
        return Err(field_error(task, "mode", "not now, minutes or night"));
    }
    let size = serde_json::to_vec(&profile.params).map_or(usize::MAX, |bytes| bytes.len());
    if size > MAX_PARAMS_BYTES {
        return Err(field_error(task, "params", "larger than 2048 bytes"));
    }
    if !profile.params.keys().all(|key| param_key_ok(key)) {
        return Err(field_error(
            task,
            "params",
            "using a name that is not allowed",
        ));
    }
    check_task_params(profile)?;
    if let Some(fallback) = &profile.fallback
        && kind_info(fallback).is_none_or(|info| !info.capability.needs_profile())
    {
        return Err(field_error(task, "fallback", "not a task with a profile"));
    }
    Ok(())
}

/// The settings only one task has: the confidence threshold of the trap marks and the voices.
fn check_task_params(profile: &Profile) -> Result<(), ProfileError> {
    let task = profile.task.as_str();
    if task == TRAP_MARK_TASK
        && let Some(value) = profile.params.get("trap_min_confidence")
        && !value
            .as_f64()
            .is_some_and(|number| TRAP_MIN_CONFIDENCE_RANGE.contains(&number))
    {
        return Err(field_error(
            task,
            "params.trap_min_confidence",
            "not a number from 0.50 to 1.00",
        ));
    }
    if task == ANSWER_SUGGEST_TASK
        && let Some(value) = profile.params.get("answer_min_confidence")
        && !value
            .as_f64()
            .is_some_and(|number| TRAP_MIN_CONFIDENCE_RANGE.contains(&number))
    {
        return Err(field_error(
            task,
            "params.answer_min_confidence",
            "not a number from 0.50 to 1.00",
        ));
    }
    if task == CLASSIFY_TASK
        && let Some(value) = profile.params.get("classify_min_confidence")
        && !value
            .as_f64()
            .is_some_and(|number| TRAP_MIN_CONFIDENCE_RANGE.contains(&number))
    {
        return Err(field_error(
            task,
            "params.classify_min_confidence",
            "not a number from 0.50 to 1.00",
        ));
    }
    if task == COLLOCATIONS_TASK
        && let Some(value) = profile.params.get("collocation_min_confidence")
        && !value
            .as_f64()
            .is_some_and(|number| TRAP_MIN_CONFIDENCE_RANGE.contains(&number))
    {
        return Err(field_error(
            task,
            "params.collocation_min_confidence",
            "not a number from 0.50 to 1.00",
        ));
    }
    if task == GRAMMAR_EXERCISES_TASK {
        check_solver_model(profile)?;
    }
    if task == TTS_TASK
        && let Err(field) = parse_voices(&profile.params)
    {
        return Err(field_error(
            task,
            if field == "default_voice" {
                "params.default_voice"
            } else {
                "params.voices"
            },
            "not a valid list of voices with one of them as the default",
        ));
    }
    Ok(())
}

/// The second model that solves the exercises blind. A real provider needs one that is not the
/// model that wrote them; the fake provider takes anything.
fn check_solver_model(profile: &Profile) -> Result<(), ProfileError> {
    let task = profile.task.as_str();
    let wrong = || {
        field_error(
            task,
            "params.solver_model",
            "not a model of 1 to 100 characters without spaces, different from the model",
        )
    };
    let fits = |name: &str| {
        (1..=MAX_MODEL_CHARS).contains(&name.chars().count())
            && !name.chars().any(|c| c.is_whitespace() || c.is_control())
    };
    match profile.params.get("solver_model") {
        None if profile.provider == PROVIDER_FAKE => Ok(()),
        None => Err(wrong()),
        Some(Value::String(name)) if fits(name) => {
            if profile.provider != PROVIDER_FAKE && *name == profile.model {
                Err(wrong())
            } else {
                Ok(())
            }
        }
        Some(_) => Err(wrong()),
    }
}

/// The model that solves the exercises of `grammar.exercises`: the one named in the profile, or
/// the writer's own when the profile names none (only the fake provider may have none).
pub fn solver_model(profile: &Profile) -> String {
    profile
        .params
        .get("solver_model")
        .and_then(Value::as_str)
        .map_or_else(|| profile.model.clone(), str::to_owned)
}

/// The confidence from which a trap mark is kept.
pub fn trap_min_confidence(profile: &Profile) -> f64 {
    profile
        .params
        .get("trap_min_confidence")
        .and_then(Value::as_f64)
        .filter(|number| TRAP_MIN_CONFIDENCE_RANGE.contains(number))
        .unwrap_or(DEFAULT_TRAP_MIN_CONFIDENCE)
}

/// The confidence from which a proposed answer is kept.
pub fn answer_min_confidence(profile: &Profile) -> f64 {
    profile
        .params
        .get("answer_min_confidence")
        .and_then(Value::as_f64)
        .filter(|number| TRAP_MIN_CONFIDENCE_RANGE.contains(number))
        .unwrap_or(DEFAULT_ANSWER_MIN_CONFIDENCE)
}

/// The confidence from which a label of `import.classify` is kept.
pub fn classify_min_confidence(profile: &Profile) -> f64 {
    profile
        .params
        .get("classify_min_confidence")
        .and_then(Value::as_f64)
        .filter(|number| TRAP_MIN_CONFIDENCE_RANGE.contains(number))
        .unwrap_or(DEFAULT_CLASSIFY_MIN_CONFIDENCE)
}

/// The confidence from which a collocation needs no check.
pub fn collocation_min_confidence(profile: &Profile) -> f64 {
    profile
        .params
        .get("collocation_min_confidence")
        .and_then(Value::as_f64)
        .filter(|number| TRAP_MIN_CONFIDENCE_RANGE.contains(number))
        .unwrap_or(DEFAULT_COLLOCATION_MIN_CONFIDENCE)
}

pub fn validate_reason(task: &str, reason: &str) -> Result<(), ProfileError> {
    if reason.chars().count() > MAX_REASON_CHARS || reason.chars().any(char::is_control) {
        return Err(field_error(task, "reason", "longer than 200 characters"));
    }
    Ok(())
}

pub fn allowed_providers(capability: Capability) -> &'static [&'static str] {
    match capability {
        Capability::Llm => &[PROVIDER_CLAUDE, PROVIDER_FAKE],
        Capability::Stt => &[PROVIDER_WHISPER_LOCAL, PROVIDER_FAKE],
        Capability::Tts => &[PROVIDER_FAKE],
        Capability::File | Capability::Compute => &[],
    }
}

fn field_error(task: &str, field: &'static str, problem: &'static str) -> ProfileError {
    ProfileError::Field {
        task: task.to_owned(),
        field,
        problem,
    }
}

fn number(task: &str, map: &Map<String, Value>, field: &'static str) -> Result<u32, ProfileError> {
    let value = map
        .get(field)
        .ok_or_else(|| field_error(task, field, "missing"))?;
    value
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n >= 1)
        .ok_or_else(|| field_error(task, field, "not a whole number from 1"))
}

fn text(task: &str, map: &Map<String, Value>, field: &'static str) -> Result<String, ProfileError> {
    match map.get(field) {
        None => Err(field_error(task, field, "missing")),
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(value.clone()),
        Some(_) => Err(field_error(task, field, "not a non-empty text")),
    }
}

fn object(
    task: &str,
    map: &Map<String, Value>,
    field: &'static str,
) -> Result<Map<String, Value>, ProfileError> {
    match map.get(field) {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(value)) => Ok(value.clone()),
        Some(_) => Err(field_error(task, field, "not an object")),
    }
}

fn parse_entry(index: usize, entry: &Value) -> Result<Profile, ProfileError> {
    let Value::Object(map) = entry else {
        return Err(ProfileError::Entry {
            index,
            field: "profile",
            problem: "not an object",
        });
    };
    let task = match map.get("task") {
        Some(Value::String(task)) if !task.is_empty() => task.clone(),
        _ => {
            return Err(ProfileError::Entry {
                index,
                field: "task",
                problem: "missing or not a text",
            });
        }
    };
    let Some(info) = kind_info(&task) else {
        return Err(field_error(&task, "task", "not a kind of job"));
    };
    if !info.capability.needs_profile() {
        return Err(field_error(&task, "task", "a kind that uses no AI profile"));
    }
    let provider = text(&task, map, "provider")?;
    if !allowed_providers(info.capability).contains(&provider.as_str()) {
        return Err(field_error(
            &task,
            "provider",
            "not allowed for this kind of task",
        ));
    }
    let mode = match map.get("mode") {
        None => Priority::Now.as_str().to_owned(),
        Some(Value::String(mode)) if Priority::parse(mode).is_some() => mode.clone(),
        Some(_) => return Err(field_error(&task, "mode", "not now, minutes or night")),
    };
    let fallback = match map.get("fallback") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => Some(name.clone()),
        Some(_) => return Err(field_error(&task, "fallback", "not null or a text")),
    };
    let state = match map.get("state") {
        None => STATE_ACTIVE.to_owned(),
        Some(Value::String(state)) if state == STATE_ACTIVE => state.clone(),
        Some(_) => return Err(field_error(&task, "state", "not active")),
    };
    let profile = Profile {
        version: number(&task, map, "version")?,
        model: text(&task, map, "model")?,
        params: object(&task, map, "params")?,
        prompt_version: number(&task, map, "prompt_version")?,
        limits: object(&task, map, "limits")?,
        provider,
        mode,
        fallback,
        state,
        task,
    };
    validate(&profile)?;
    Ok(profile)
}

/// The active profile of each task. Shared by the API (to snapshot at accept time) and by tests
/// that swap a profile while jobs wait.
#[derive(Debug, Default)]
pub struct Profiles {
    active: RwLock<BTreeMap<String, Profile>>,
}

impl Profiles {
    /// No profile at all: every `llm` and `stt` kind answers `NO_PROFILE`.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Every `llm` and `stt` kind with its built-in profile.
    pub fn built_in() -> Self {
        let profiles = Self::empty();
        for kind in KINDS {
            if let Some(profile) = Profile::built_in(kind.name, kind.capability) {
                profiles.set(profile);
            }
        }
        profiles
    }

    /// The built-in profiles, with the ones of the file laid over them.
    pub fn from_json(text: &str) -> Result<Self, ProfileError> {
        let value: Value = serde_json::from_str(text).map_err(|error| ProfileError::NotJson {
            line: error.line(),
            column: error.column(),
        })?;
        let Some(Value::Array(entries)) = value.get("profiles") else {
            return Err(ProfileError::BadShape);
        };
        let profiles = Self::built_in();
        let mut seen: Vec<String> = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            let profile = parse_entry(index, entry)?;
            if seen.contains(&profile.task) {
                return Err(ProfileError::Duplicate { task: profile.task });
            }
            seen.push(profile.task.clone());
            profiles.set(profile);
        }
        Ok(profiles)
    }

    pub fn set(&self, profile: Profile) {
        self.active
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(profile.task.clone(), profile);
    }

    /// Every profile of the list, sorted by task.
    pub fn all(&self) -> Vec<Profile> {
        self.active
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }

    pub fn active(&self, kind: &str) -> Option<ProfileSnapshot> {
        self.active
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(kind)
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = r#"{"profiles": [
        {"task": "import.ocr", "version": 3, "provider": "claude", "model": "m-1",
         "prompt_version": 1, "params": {"temperature": 0.0}},
        {"task": "stt.words", "version": 2, "provider": "whisper_local", "model": "small.en",
         "prompt_version": 1}
    ]}"#;

    #[test]
    fn f14_r02_profile_file_loads_and_snapshot_has_provider_model_prompt_version() {
        let profiles = Profiles::from_json(TWO).unwrap();
        let ocr = profiles.active("import.ocr").unwrap();
        assert_eq!(
            (ocr.provider.as_str(), ocr.model.as_str()),
            ("claude", "m-1")
        );
        assert_eq!((ocr.prompt_version, ocr.version), (1, 3));
        assert_eq!(profiles.active("stt.words").unwrap().model, "small.en");
        assert!(profiles.active("import.page_split").is_none());
    }

    fn refused(text: &str) -> String {
        Profiles::from_json(text).unwrap_err().to_string()
    }

    #[test]
    fn f14_r02_profile_file_with_bad_provider_or_missing_field_is_refused() {
        let secret = "sk-ant-SECRET-VALUE";
        let bad_provider = format!(
            r#"{{"profiles": [{{"task": "import.ocr", "version": 1, "provider": "{secret}",
            "model": "m", "prompt_version": 1}}]}}"#
        );
        let message = refused(&bad_provider);
        assert!(message.contains("import.ocr") && message.contains("provider"));
        assert!(!message.contains(secret));
        let wrong_capability = r#"{"profiles": [{"task": "import.ocr", "version": 1,
            "provider": "whisper_local", "model": "m", "prompt_version": 1}]}"#;
        assert!(refused(wrong_capability).contains("provider"));
        let missing = r#"{"profiles": [{"task": "import.ocr", "version": 1,
            "provider": "claude", "prompt_version": 1}]}"#;
        let message = refused(missing);
        assert!(message.contains("import.ocr") && message.contains("model"));
        let two = r#"{"profiles": [
            {"task": "import.ocr", "version": 1, "provider": "fake", "model": "a", "prompt_version": 1},
            {"task": "import.ocr", "version": 2, "provider": "fake", "model": "b", "prompt_version": 1}]}"#;
        assert!(refused(two).contains("import.ocr"));
        let file_kind = r#"{"profiles": [{"task": "import.page_split", "version": 1,
            "provider": "fake", "model": "a", "prompt_version": 1}]}"#;
        assert!(refused(file_kind).contains("import.page_split"));
        let draft = r#"{"profiles": [{"task": "import.ocr", "version": 1, "provider": "fake",
            "model": "a", "prompt_version": 1, "state": "draft"}]}"#;
        assert!(refused(draft).contains("state"));
        assert!(!refused("{\"profiles\": [1, \"sk-ant-LEAK\"").contains("LEAK"));
    }

    #[test]
    fn the_example_file_is_accepted() {
        let text = include_str!("../../config/ai-profiles.example.json");
        let profiles = Profiles::from_json(text).unwrap();
        assert_eq!(profiles.active("stt.words").unwrap().model, "medium.en");
        assert_eq!(profiles.active("import.ocr").unwrap().provider, "claude");
    }

    #[test]
    fn f14_r02_without_a_file_every_llm_and_stt_kind_gets_a_fake_profile() {
        let profiles = Profiles::built_in();
        let stt = profiles.active("stt.words").unwrap();
        assert_eq!(
            (stt.provider.as_str(), stt.model.as_str()),
            ("whisper_local", "medium.en")
        );
        for task in ["import.ocr", "import.detect_tests", "import.transcript"] {
            assert_eq!(profiles.active(task).unwrap().provider, "fake", "{task}");
        }
        assert!(profiles.active("import.page_split").is_none());
        assert!(profiles.active("import.align").is_none());
    }
}
