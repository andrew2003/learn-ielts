//! Providers behind traits. A handler asks [`AdapterSet`] for the client of a job's profile and
//! never learns which provider answers.

use std::sync::Arc;

use serde::Serialize;

use crate::domain::codes::{JobCode, JobError};
use crate::domain::kinds::Capability;
use crate::domain::profile::{
    PROVIDER_CLAUDE, PROVIDER_FAKE, PROVIDER_WHISPER_LOCAL, ProfileSnapshot, allowed_providers,
};
use crate::secret::Secret;

pub mod claude;
pub mod fake;
pub mod llm;
pub mod material;
pub mod object_store;
pub mod structured;
pub mod stt;
pub mod tts;
pub mod whisper_local;

use claude::{ClaudeClient, ClaudeSettings};
use fake::FakeLlm;
use llm::LlmClient;
use stt::{FakeStt, SttEngine};
use tts::{FakeTts, TtsEngine};
use whisper_local::{WhisperLocal, WhisperSettings};

/// A key shorter than this shows nothing: four characters would be too much of it.
const MIN_KEY_CHARS_TO_SHOW: usize = 12;
const SHOWN_KEY_CHARS: usize = 4;

/// What an administrator may know about a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProviderStatus {
    pub provider: &'static str,
    pub capabilities: Vec<&'static str>,
    /// Whether this process can call it.
    pub configured: bool,
    pub key_last4: Option<String>,
}

fn last4(key: &Secret) -> Option<String> {
    let count = key.expose().chars().count();
    (count >= MIN_KEY_CHARS_TO_SHOW)
        .then(|| key.expose().chars().skip(count - SHOWN_KEY_CHARS).collect())
}

/// Every provider the code knows. Only the last characters of a key are kept.
pub fn provider_statuses(
    adapters: &AdapterSet,
    anthropic_key: Option<&Secret>,
) -> Vec<ProviderStatus> {
    [PROVIDER_CLAUDE, PROVIDER_FAKE, PROVIDER_WHISPER_LOCAL]
        .into_iter()
        .map(|provider| ProviderStatus {
            provider,
            capabilities: [Capability::Llm, Capability::Stt, Capability::Tts]
                .into_iter()
                .filter(|capability| allowed_providers(*capability).contains(&provider))
                .map(Capability::as_str)
                .collect(),
            configured: adapters.has(provider),
            key_last4: anthropic_key
                .filter(|_| provider == PROVIDER_CLAUDE)
                .and_then(last4),
        })
        .collect()
}

/// `fake` never uses a network or a child process, whatever the profiles say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Fake,
    Live,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AdapterError {
    #[error("the model provider address is not on the list of allowed hosts")]
    HostNotAllowed,
    #[error("the HTTP client cannot be built")]
    HttpClient,
    #[error("WHISPER_COMMAND is empty")]
    NoSttCommand,
    #[error("live mode needs the settings of the model provider")]
    MissingClaude,
    #[error("live mode needs the settings of the speech engine")]
    MissingWhisper,
}

/// What live mode needs. Both parts are only read in live mode.
#[derive(Debug, Clone, Default)]
pub struct LiveSettings {
    pub claude: Option<ClaudeSettings>,
    pub whisper: Option<WhisperSettings>,
}

/// Builds the real clients. Tests give one that fails when called, to prove fake mode builds
/// nothing real.
pub trait AdapterFactory: Send + Sync {
    fn claude(&self, settings: &ClaudeSettings) -> Result<Arc<dyn LlmClient>, AdapterError>;
    fn whisper(&self, settings: &WhisperSettings) -> Result<Arc<dyn SttEngine>, AdapterError>;
}

pub struct RealFactory;

impl AdapterFactory for RealFactory {
    fn claude(&self, settings: &ClaudeSettings) -> Result<Arc<dyn LlmClient>, AdapterError> {
        Ok(Arc::new(ClaudeClient::new(settings)?))
    }

    fn whisper(&self, settings: &WhisperSettings) -> Result<Arc<dyn SttEngine>, AdapterError> {
        Ok(Arc::new(WhisperLocal::new(settings)?))
    }
}

pub struct AdapterSet {
    mode: Mode,
    fake_llm: Arc<dyn LlmClient>,
    fake_stt: Arc<dyn SttEngine>,
    fake_tts: Arc<dyn TtsEngine>,
    claude: Option<Arc<dyn LlmClient>>,
    whisper: Option<Arc<dyn SttEngine>>,
}

impl AdapterSet {
    /// Fake mode builds only the fakes. Live mode builds the real clients now, so a wrong
    /// address stops the service at start.
    pub fn build(
        mode: Mode,
        live: &LiveSettings,
        factory: &dyn AdapterFactory,
    ) -> Result<Self, AdapterError> {
        let (claude, whisper) = match mode {
            Mode::Fake => (None, None),
            Mode::Live => {
                let claude = live.claude.as_ref().ok_or(AdapterError::MissingClaude)?;
                let whisper = live.whisper.as_ref().ok_or(AdapterError::MissingWhisper)?;
                (
                    Some(factory.claude(claude)?),
                    Some(factory.whisper(whisper)?),
                )
            }
        };
        Ok(Self {
            mode,
            fake_llm: Arc::new(FakeLlm::new()),
            fake_stt: Arc::new(FakeStt),
            fake_tts: Arc::new(FakeTts),
            claude,
            whisper,
        })
    }

    /// All fakes, for tests.
    pub fn fake() -> Self {
        Self {
            mode: Mode::Fake,
            fake_llm: Arc::new(FakeLlm::new()),
            fake_stt: Arc::new(FakeStt),
            fake_tts: Arc::new(FakeTts),
            claude: None,
            whisper: None,
        }
    }

    /// The same set with another fake model, for tests that script the answers.
    #[must_use]
    pub fn with_llm(mut self, client: Arc<dyn LlmClient>) -> Self {
        self.fake_llm = client;
        self
    }

    #[must_use]
    pub fn with_stt(mut self, engine: Arc<dyn SttEngine>) -> Self {
        self.fake_stt = engine;
        self
    }

    /// The same set with another fake speech engine, for tests that script the answers.
    #[must_use]
    pub fn with_tts(mut self, engine: Arc<dyn TtsEngine>) -> Self {
        self.fake_tts = engine;
        self
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether a client of this provider was built.
    pub fn has(&self, provider: &str) -> bool {
        match provider {
            PROVIDER_FAKE => true,
            PROVIDER_CLAUDE => self.claude.is_some(),
            PROVIDER_WHISPER_LOCAL => self.whisper.is_some(),
            _ => false,
        }
    }

    /// The model client of the profile the job was accepted with; the live profile file does
    /// not decide. In fake mode it is always the fake.
    pub fn llm_for(&self, profile: &ProfileSnapshot) -> Result<Arc<dyn LlmClient>, JobError> {
        let wrong = || JobError::permanent(JobCode::Internal);
        if self.mode == Mode::Fake {
            return Ok(self.fake_llm.clone());
        }
        match profile.provider.as_str() {
            PROVIDER_FAKE => Ok(self.fake_llm.clone()),
            PROVIDER_CLAUDE => self.claude.clone().ok_or_else(wrong),
            _ => Err(wrong()),
        }
    }

    pub fn stt_for(&self, profile: &ProfileSnapshot) -> Result<Arc<dyn SttEngine>, JobError> {
        let wrong = || JobError::permanent(JobCode::Internal);
        if self.mode == Mode::Fake {
            return Ok(self.fake_stt.clone());
        }
        match profile.provider.as_str() {
            PROVIDER_FAKE => Ok(self.fake_stt.clone()),
            PROVIDER_WHISPER_LOCAL => self.whisper.clone().ok_or_else(wrong),
            _ => Err(wrong()),
        }
    }

    /// Only the fake engine exists; a profile that names another provider is refused when it is
    /// loaded.
    pub fn tts_for(&self, profile: &ProfileSnapshot) -> Result<Arc<dyn TtsEngine>, JobError> {
        if self.mode == Mode::Fake || profile.provider == PROVIDER_FAKE {
            Ok(self.fake_tts.clone())
        } else {
            Err(JobError::permanent(JobCode::Internal))
        }
    }
}
