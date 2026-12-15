//! Speech of a word or a sentence: which text is accepted, how it is made comparable, and the key
//! of the stored audio. The text is never stored: only its hash and length.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const KIND: &str = "tts.synthesize";
pub const SCHEMA: &str = "tts_audio@1";
pub const MAX_WORD_CHARS: usize = 40;
pub const MAX_SENTENCE_CHARS: usize = 500;
/// The `owner_key` of text the system wrote: shared by everybody.
pub const SYSTEM_OWNER: Uuid = Uuid::nil();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Word,
    Sentence,
}

impl Unit {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "word" => Some(Self::Word),
            "sentence" => Some(Self::Sentence),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Word => "word",
            Self::Sentence => "sentence",
        }
    }

    const fn max_chars(self) -> usize {
        match self {
            Self::Word => MAX_WORD_CHARS,
            Self::Sentence => MAX_SENTENCE_CHARS,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    User(Uuid),
    System,
}

impl Owner {
    /// The user, or the nil UUID for the system.
    pub fn key(self) -> Uuid {
        match self {
            Self::User(id) => id,
            Self::System => SYSTEM_OWNER,
        }
    }

    pub fn user_id(self) -> Option<Uuid> {
        match self {
            Self::User(id) => Some(id),
            Self::System => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User(_) => "user",
            Self::System => "system",
        }
    }
}

/// Why a text is refused. The code is the one of the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextProblem {
    Empty,
    TooLong,
    Invalid,
}

impl TextProblem {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Empty => "TEXT_EMPTY",
            Self::TooLong => "TEXT_TOO_LONG",
            Self::Invalid => "TEXT_INVALID",
        }
    }
}

/// Trims, joins runs of white space (a line break too) into one space, and refuses any other
/// control character, a space inside a word, and a text longer than its unit allows. Letters are
/// never changed: "US" and "us" are spoken differently.
pub fn normalise(unit: Unit, text: &str) -> Result<String, TextProblem> {
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
    {
        return Err(TextProblem::Invalid);
    }
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.is_empty() {
        return Err(TextProblem::Empty);
    }
    if unit == Unit::Word && joined.contains(' ') {
        return Err(TextProblem::Invalid);
    }
    if joined.chars().count() > unit.max_chars() {
        return Err(TextProblem::TooLong);
    }
    Ok(joined)
}

pub fn text_sha256(normalised: &str) -> String {
    Sha256::digest(normalised.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The id of the resource of a job, the same for the same owner, voice and text.
pub fn resource_id(owner: Owner, voice_id: &str, text_sha256: &str) -> Uuid {
    let digest = Sha256::digest(format!("tts:{}:{voice_id}:{text_sha256}", owner.key()));
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_random_bytes(bytes).into_uuid()
}

/// The live-dedupe key of a job: a second request for the same owner, voice and text while the
/// first one runs gets the same job.
pub fn dedupe_key(owner: Owner, voice_id: &str, text_sha256: &str) -> String {
    format!("tts:{}:{voice_id}:{text_sha256}", owner.key())
}

/// The voice that speaks: the one asked for when the profile has it, else the default.
pub fn resolve_voice<'a>(
    requested: Option<&'a str>,
    known: impl Fn(&str) -> bool,
    default: &'a str,
) -> &'a str {
    match requested {
        Some(id) if known(id) => id,
        _ => default,
    }
}

/// The `TtsAudio` of the contract, and the `output` of a finished job.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioView {
    pub audio_id: Uuid,
    pub object_key: String,
    pub content_type: String,
    pub duration_ms: u32,
    pub voice_id: String,
    pub requested_voice_id: String,
    pub unit: String,
}

impl AudioView {
    pub fn to_json(&self) -> Value {
        json!({
            "audio_id": self.audio_id,
            "object_key": self.object_key,
            "content_type": self.content_type,
            "duration_ms": self.duration_ms,
            "voice_id": self.voice_id,
            "requested_voice_id": self.requested_voice_id,
            "fallback": self.voice_id != self.requested_voice_id,
            "label": super::voices::VOICE_LABEL,
            "unit": self.unit,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f03_r04_text_is_made_comparable_and_checked() {
        let sentence = |text| normalise(Unit::Sentence, text);
        assert_eq!(sentence("  Hello   world "), Ok("Hello world".to_owned()));
        assert_eq!(sentence("Hello\n  world"), Ok("Hello world".to_owned()));
        assert_eq!(sentence("   "), Err(TextProblem::Empty));
        assert_eq!(sentence(""), Err(TextProblem::Empty));
        assert_eq!(sentence("bell\u{7}"), Err(TextProblem::Invalid));
        let long = "a".repeat(500);
        assert_eq!(sentence(&long).map(|t| t.len()), Ok(500));
        let too_long = "a".repeat(501);
        assert_eq!(sentence(&too_long), Err(TextProblem::TooLong));
        assert_eq!(normalise(Unit::Word, "name"), Ok("name".to_owned()));
        assert_eq!(
            normalise(Unit::Word, "two words"),
            Err(TextProblem::Invalid)
        );
        assert_eq!(
            normalise(Unit::Word, &"a".repeat(41)),
            Err(TextProblem::TooLong)
        );
        assert_ne!(text_sha256("US"), text_sha256("us"));
        assert_eq!(text_sha256("x").len(), 64);
    }

    #[test]
    fn f03_r04_owner_and_voice_rules() {
        let user = Uuid::now_v7();
        assert_eq!(Owner::User(user).key(), user);
        assert_eq!(Owner::System.key(), Uuid::nil());
        let sha = text_sha256("x");
        assert_eq!(
            resource_id(Owner::System, "v", &sha),
            resource_id(Owner::System, "v", &sha)
        );
        assert_ne!(
            resource_id(Owner::User(user), "v", &sha),
            resource_id(Owner::System, "v", &sha)
        );
        let known = |id: &str| id == "a" || id == "b";
        assert_eq!(resolve_voice(Some("a"), known, "b"), "a");
        assert_eq!(resolve_voice(Some("zzz"), known, "b"), "b");
        assert_eq!(resolve_voice(None, known, "b"), "b");
    }
}
