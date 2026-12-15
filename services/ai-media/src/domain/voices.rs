//! The voices of the `tts.synthesize` profile. They live in `params`, so changing a voice is a new
//! profile version and never a code change.

use serde::Serialize;
use serde_json::{Map, Value};

pub const ACCENTS: [&str; 4] = ["british", "american", "australian", "other"];
pub const MAX_VOICES: usize = 12;
pub const MAX_VOICE_ID_CHARS: usize = 40;
const MAX_VOICE_NAME_CHARS: usize = 60;
/// The label every voice carries. The app turns the code into its own words.
pub const VOICE_LABEL: &str = "AI_VOICE";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Voice {
    pub id: String,
    pub name: String,
    pub accent: String,
    pub label: &'static str,
}

/// `^[a-z0-9][a-z0-9_-]{0,39}$`
pub fn voice_id_ok(id: &str) -> bool {
    let mut chars = id.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id.chars().count() <= MAX_VOICE_ID_CHARS
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// The voices and the default one of a profile's `params`, or the name of the field that is wrong.
pub fn parse_voices(params: &Map<String, Value>) -> Result<(Vec<Voice>, String), &'static str> {
    let Some(Value::Array(entries)) = params.get("voices") else {
        return Err("voices");
    };
    if entries.is_empty() || entries.len() > MAX_VOICES {
        return Err("voices");
    }
    let mut voices: Vec<Voice> = Vec::with_capacity(entries.len());
    for entry in entries {
        let Value::Object(map) = entry else {
            return Err("voices");
        };
        let text = |name: &str| map.get(name).and_then(Value::as_str);
        let (Some(id), Some(name), Some(accent)) = (text("id"), text("name"), text("accent"))
        else {
            return Err("voices");
        };
        let name_chars = name.chars().count();
        if !voice_id_ok(id)
            || !(1..=MAX_VOICE_NAME_CHARS).contains(&name_chars)
            || name.chars().any(char::is_control)
            || !ACCENTS.contains(&accent)
            || voices.iter().any(|voice| voice.id == id)
        {
            return Err("voices");
        }
        voices.push(Voice {
            id: id.to_owned(),
            name: name.to_owned(),
            accent: accent.to_owned(),
            label: VOICE_LABEL,
        });
    }
    let default = params
        .get("default_voice")
        .and_then(Value::as_str)
        .filter(|id| voices.iter().any(|voice| voice.id == *id))
        .ok_or("default_voice")?;
    Ok((voices.clone(), default.to_owned()))
}

/// The voices a profile offers, or none when its `params` are wrong (such a profile is refused
/// when it is loaded, so this is only a guard).
pub fn voices_of(params: &Map<String, Value>) -> Option<(Vec<Voice>, String)> {
    parse_voices(params).ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn params(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn f03_r04_voice_list_rules() {
        let good = params(json!({"default_voice": "a-1", "voices": [
            {"id": "a-1", "name": "One", "accent": "british"},
            {"id": "b_2", "name": "Two", "accent": "other"}]}));
        let (voices, default) = parse_voices(&good).unwrap();
        assert_eq!((voices.len(), default.as_str()), (2, "a-1"));
        assert!(voices.iter().all(|voice| voice.label == "AI_VOICE"));

        let bad = |value: Value| parse_voices(&params(value)).unwrap_err();
        let one = json!({"id": "a", "name": "A", "accent": "british"});
        assert_eq!(bad(json!({"default_voice": "a"})), "voices");
        assert_eq!(bad(json!({"default_voice": "a", "voices": []})), "voices");
        assert_eq!(
            bad(json!({"default_voice": "a", "voices": [one, one]})),
            "voices"
        );
        let many: Vec<Value> = (0..13)
            .map(|n| json!({"id": format!("v{n}"), "name": "V", "accent": "other"}))
            .collect();
        assert_eq!(
            bad(json!({"default_voice": "v0", "voices": many})),
            "voices"
        );
        for broken in [
            json!({"id": "A", "name": "A", "accent": "british"}),
            json!({"id": "-a", "name": "A", "accent": "british"}),
            json!({"id": "a", "name": "", "accent": "british"}),
            json!({"id": "a", "name": "A", "accent": "martian"}),
            json!({"id": "a", "name": "A"}),
        ] {
            assert_eq!(
                bad(json!({"default_voice": "a", "voices": [broken]})),
                "voices"
            );
        }
        assert_eq!(
            bad(json!({"default_voice": "zzz", "voices": [one]})),
            "default_voice"
        );
        assert_eq!(bad(json!({"voices": [one]})), "default_voice");
    }
}
