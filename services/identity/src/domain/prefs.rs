//! The study profile (onboarding answers) and the settings: what each value may be.

use common::problem::FieldError;
use serde_json::{Map, Number, Value};
use time::{Date, Month};
use uuid::Uuid;

pub const DEFAULT_MINUTES_PER_DAY: i32 = 20;
pub const DEFAULT_DAYS_PER_WEEK: i32 = 5;
pub const BAND_KEYS: [&str; 5] = ["overall", "listening", "reading", "writing", "speaking"];
pub const SKILLS: [&str; 4] = ["listening", "reading", "writing", "speaking"];
pub const PROFILE_FIELDS: [&str; 7] = [
    "current_band",
    "target_band",
    "exam_date",
    "weakest_skill",
    "minutes_per_day",
    "days_per_week",
    "onboarding_done",
];
pub const SETTINGS_FIELDS: [&str; 9] = [
    "explain_lang",
    "reminder_time",
    "theme",
    "font_scale",
    "shortcuts",
    "diagnose_limit",
    "transcript_after_replays",
    "dictation_level",
    "voice_id",
];
const EXPLAIN_LANGS: [&str; 3] = ["vi", "en", "both"];
const THEMES: [&str; 3] = ["light", "dark", "system"];
const DICTATION_LEVELS: [&str; 4] = ["auto", "words", "half", "full"];
const FONT_SCALES: [i32; 4] = [90, 100, 115, 130];
const MIN_YEAR: i32 = 2020;
const MAX_YEAR: i32 = 2100;

/// Declared bands in half-band steps, as twice the band (13 is 6.5). `None` is not given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bands {
    pub values: [Option<u8>; 5],
}

impl Bands {
    /// Every key, `null` when not given: the shape of the contract's `BandSet`.
    pub fn to_json(self) -> Value {
        let mut map = Map::new();
        for (key, value) in BAND_KEYS.iter().zip(self.values) {
            map.insert((*key).to_owned(), value.map_or(Value::Null, half_to_json));
        }
        Value::Object(map)
    }

    /// The stored form: only the keys that are given.
    pub fn to_stored(self) -> Value {
        let mut map = Map::new();
        for (key, value) in BAND_KEYS.iter().zip(self.values) {
            if let Some(half) = value {
                map.insert((*key).to_owned(), half_to_json(half));
            }
        }
        Value::Object(map)
    }

    pub fn from_stored(value: &Value) -> Self {
        let mut bands = Self::default();
        if let Value::Object(map) = value {
            for (slot, key) in bands.values.iter_mut().zip(BAND_KEYS) {
                *slot = map.get(key).and_then(Value::as_f64).and_then(to_half);
            }
        }
        bands
    }
}

fn half_to_json(half: u8) -> Value {
    if half.is_multiple_of(2) {
        Value::from(half / 2)
    } else {
        Number::from_f64(f64::from(half) / 2.0).map_or(Value::Null, Value::Number)
    }
}

fn to_half(number: f64) -> Option<u8> {
    let doubled = number * 2.0;
    let in_range = (0.0..=18.0).contains(&doubled);
    if in_range && doubled.fract() == 0.0 {
        Some(doubled as u8)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileData {
    pub current_band: Bands,
    pub target_band: Bands,
    pub exam_date: Option<Date>,
    pub weakest_skill: Option<String>,
    pub minutes_per_day: Option<i32>,
    pub days_per_week: Option<i32>,
    pub onboarding_done: bool,
}

impl ProfileData {
    /// Names (`profile.exam_date`) of the fields that differ from `other`. Never a value.
    pub fn changed_from(&self, other: &Self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.current_band != other.current_band {
            names.push("profile.current_band");
        }
        if self.target_band != other.target_band {
            names.push("profile.target_band");
        }
        if self.exam_date != other.exam_date {
            names.push("profile.exam_date");
        }
        if self.weakest_skill != other.weakest_skill {
            names.push("profile.weakest_skill");
        }
        if self.minutes_per_day != other.minutes_per_day {
            names.push("profile.minutes_per_day");
        }
        if self.days_per_week != other.days_per_week {
            names.push("profile.days_per_week");
        }
        if self.onboarding_done != other.onboarding_done {
            names.push("profile.onboarding_done");
        }
        names
    }

    /// The contract's `Profile`, defaults applied and named.
    pub fn to_json(&self) -> Value {
        let mut defaults_used = Vec::new();
        if self.days_per_week.is_none() {
            defaults_used.push("days_per_week");
        }
        if self.minutes_per_day.is_none() {
            defaults_used.push("minutes_per_day");
        }
        serde_json::json!({
            "current_band": self.current_band.to_json(),
            "target_band": self.target_band.to_json(),
            "exam_date": self.exam_date.map(format_date),
            "weakest_skill": self.weakest_skill,
            "minutes_per_day": self.minutes_per_day.unwrap_or(DEFAULT_MINUTES_PER_DAY),
            "days_per_week": self.days_per_week.unwrap_or(DEFAULT_DAYS_PER_WEEK),
            "onboarding_done": self.onboarding_done,
            "defaults_used": defaults_used,
        })
    }
}

pub fn format_date(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

fn parse_date(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    if ![year, month, day]
        .iter()
        .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let year: i32 = year.parse().ok()?;
    if !(MIN_YEAR..=MAX_YEAR).contains(&year) {
        return None;
    }
    let month = Month::try_from(month.parse::<u8>().ok()?).ok()?;
    Date::from_calendar_date(year, month, day.parse().ok()?).ok()
}

fn bands(value: Option<&Value>, field: &str, errors: &mut Vec<FieldError>) -> Bands {
    let mut result = Bands::default();
    match value {
        None | Some(Value::Null) => {}
        Some(Value::Object(map)) => {
            for key in map.keys().filter(|key| !BAND_KEYS.contains(&key.as_str())) {
                errors.push(FieldError::new(&format!("{field}.{key}"), "UNKNOWN_FIELD"));
            }
            for (slot, key) in result.values.iter_mut().zip(BAND_KEYS) {
                match map.get(key) {
                    None | Some(Value::Null) => {}
                    Some(Value::Number(number)) => match number.as_f64().and_then(to_half) {
                        Some(half) => *slot = Some(half),
                        None => errors.push(FieldError::new(&format!("{field}.{key}"), "INVALID")),
                    },
                    Some(_) => errors.push(FieldError::new(&format!("{field}.{key}"), "INVALID")),
                }
            }
        }
        Some(_) => errors.push(FieldError::new(field, "INVALID")),
    }
    result
}

fn ranged(
    value: Option<&Value>,
    field: &str,
    range: std::ops::RangeInclusive<i32>,
    errors: &mut Vec<FieldError>,
) -> Option<i32> {
    match value {
        None | Some(Value::Null) => None,
        Some(other) => {
            let number = other
                .as_i64()
                .and_then(|number| i32::try_from(number).ok())
                .filter(|number| range.contains(number));
            if number.is_none() {
                errors.push(FieldError::new(field, "INVALID"));
            }
            number
        }
    }
}

/// `PUT` body of the profile: a missing or null field is not set. Every bad field is named.
pub fn parse_profile(map: &Map<String, Value>) -> Result<ProfileData, Vec<FieldError>> {
    let mut errors = Vec::new();
    let current_band = bands(map.get("current_band"), "current_band", &mut errors);
    let target_band = bands(map.get("target_band"), "target_band", &mut errors);
    let exam_date = match map.get("exam_date") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => {
            let date = parse_date(text);
            if date.is_none() {
                errors.push(FieldError::new("exam_date", "INVALID"));
            }
            date
        }
        Some(_) => {
            errors.push(FieldError::new("exam_date", "INVALID"));
            None
        }
    };
    let weakest_skill = match map.get("weakest_skill") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if SKILLS.contains(&text.as_str()) => Some(text.clone()),
        Some(_) => {
            errors.push(FieldError::new("weakest_skill", "INVALID"));
            None
        }
    };
    let minutes_per_day = ranged(
        map.get("minutes_per_day"),
        "minutes_per_day",
        5..=240,
        &mut errors,
    );
    let days_per_week = ranged(
        map.get("days_per_week"),
        "days_per_week",
        1..=7,
        &mut errors,
    );
    let onboarding_done = match map.get("onboarding_done") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => {
            errors.push(FieldError::new("onboarding_done", "INVALID"));
            false
        }
    };
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(ProfileData {
        current_band,
        target_band,
        exam_date,
        weakest_skill,
        minutes_per_day,
        days_per_week,
        onboarding_done,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub explain_lang: String,
    pub reminder_time: Option<String>,
    pub theme: String,
    pub font_scale: i32,
    pub shortcuts: bool,
    pub diagnose_limit: i32,
    pub transcript_after_replays: i32,
    pub dictation_level: String,
    pub voice_id: Option<Uuid>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            explain_lang: "vi".to_owned(),
            reminder_time: None,
            theme: "system".to_owned(),
            font_scale: 100,
            shortcuts: true,
            diagnose_limit: 5,
            transcript_after_replays: 2,
            dictation_level: "auto".to_owned(),
            voice_id: None,
        }
    }
}

/// The fields a `PATCH` sent. For `reminder_time` and `voice_id`, `Some(None)` clears.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SettingsPatch {
    pub explain_lang: Option<String>,
    pub reminder_time: Option<Option<String>>,
    pub theme: Option<String>,
    pub font_scale: Option<i32>,
    pub shortcuts: Option<bool>,
    pub diagnose_limit: Option<i32>,
    pub transcript_after_replays: Option<i32>,
    pub dictation_level: Option<String>,
    pub voice_id: Option<Option<Uuid>>,
}

impl Settings {
    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "explain_lang": self.explain_lang,
            "reminder_time": self.reminder_time,
            "theme": self.theme,
            "font_scale": self.font_scale,
            "shortcuts": self.shortcuts,
            "diagnose_limit": self.diagnose_limit,
            "transcript_after_replays": self.transcript_after_replays,
            "dictation_level": self.dictation_level,
            "voice_id": self.voice_id,
        })
    }

    /// The settings after `patch`, and the names (`settings.font_scale`) that really changed.
    pub fn apply(&self, patch: &SettingsPatch) -> (Self, Vec<&'static str>) {
        let mut next = self.clone();
        let mut names = Vec::new();
        if let Some(value) = &patch.explain_lang
            && *value != self.explain_lang
        {
            next.explain_lang.clone_from(value);
            names.push("settings.explain_lang");
        }
        if let Some(value) = &patch.reminder_time
            && *value != self.reminder_time
        {
            next.reminder_time.clone_from(value);
            names.push("settings.reminder_time");
        }
        if let Some(value) = &patch.theme
            && *value != self.theme
        {
            next.theme.clone_from(value);
            names.push("settings.theme");
        }
        if let Some(value) = patch.font_scale
            && value != self.font_scale
        {
            next.font_scale = value;
            names.push("settings.font_scale");
        }
        if let Some(value) = patch.shortcuts
            && value != self.shortcuts
        {
            next.shortcuts = value;
            names.push("settings.shortcuts");
        }
        if let Some(value) = patch.diagnose_limit
            && value != self.diagnose_limit
        {
            next.diagnose_limit = value;
            names.push("settings.diagnose_limit");
        }
        if let Some(value) = patch.transcript_after_replays
            && value != self.transcript_after_replays
        {
            next.transcript_after_replays = value;
            names.push("settings.transcript_after_replays");
        }
        if let Some(value) = &patch.dictation_level
            && *value != self.dictation_level
        {
            next.dictation_level.clone_from(value);
            names.push("settings.dictation_level");
        }
        if let Some(value) = patch.voice_id
            && value != self.voice_id
        {
            next.voice_id = value;
            names.push("settings.voice_id");
        }
        (next, names)
    }
}

fn is_reminder_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && [0, 1, 3, 4].iter().all(|&at| bytes[at].is_ascii_digit())
        && text[0..2].parse::<u8>().is_ok_and(|hour| hour < 24)
        && text[3..5].parse::<u8>().is_ok_and(|minute| minute < 60)
}

fn choice(
    value: Option<&Value>,
    field: &str,
    allowed: &[&str],
    errors: &mut Vec<FieldError>,
) -> Option<String> {
    let value = value?;
    match value {
        Value::String(text) if allowed.contains(&text.as_str()) => Some(text.clone()),
        _ => {
            errors.push(FieldError::new(field, "INVALID"));
            None
        }
    }
}

/// `PATCH` body of the settings. Only `reminder_time` and `voice_id` accept `null`.
pub fn parse_settings_patch(map: &Map<String, Value>) -> Result<SettingsPatch, Vec<FieldError>> {
    let mut errors = Vec::new();
    if map.is_empty() {
        return Err(vec![FieldError::new("body", "EMPTY")]);
    }
    let explain_lang = choice(
        map.get("explain_lang"),
        "explain_lang",
        &EXPLAIN_LANGS,
        &mut errors,
    );
    let theme = choice(map.get("theme"), "theme", &THEMES, &mut errors);
    let dictation_level = choice(
        map.get("dictation_level"),
        "dictation_level",
        &DICTATION_LEVELS,
        &mut errors,
    );
    let reminder_time = match map.get("reminder_time") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) if is_reminder_time(text) => Some(Some(text.clone())),
        Some(_) => {
            errors.push(FieldError::new("reminder_time", "INVALID"));
            None
        }
    };
    let voice_id = match map.get("voice_id") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) => match Uuid::parse_str(text) {
            Ok(id) => Some(Some(id)),
            Err(_) => {
                errors.push(FieldError::new("voice_id", "INVALID"));
                None
            }
        },
        Some(_) => {
            errors.push(FieldError::new("voice_id", "INVALID"));
            None
        }
    };
    let font_scale = match map.get("font_scale") {
        None => None,
        Some(value) => {
            let scale = value
                .as_i64()
                .and_then(|number| i32::try_from(number).ok())
                .filter(|number| FONT_SCALES.contains(number));
            if scale.is_none() {
                errors.push(FieldError::new("font_scale", "INVALID"));
            }
            scale
        }
    };
    let diagnose_limit = settings_int(
        map.get("diagnose_limit"),
        "diagnose_limit",
        1..=40,
        &mut errors,
    );
    let transcript_after_replays = settings_int(
        map.get("transcript_after_replays"),
        "transcript_after_replays",
        0..=5,
        &mut errors,
    );
    let shortcuts = match map.get("shortcuts") {
        None => None,
        Some(Value::Bool(flag)) => Some(*flag),
        Some(_) => {
            errors.push(FieldError::new("shortcuts", "INVALID"));
            None
        }
    };
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(SettingsPatch {
        explain_lang,
        reminder_time,
        theme,
        font_scale,
        shortcuts,
        diagnose_limit,
        transcript_after_replays,
        dictation_level,
        voice_id,
    })
}

/// Like [`ranged`], but `null` is an error here.
fn settings_int(
    value: Option<&Value>,
    field: &str,
    range: std::ops::RangeInclusive<i32>,
    errors: &mut Vec<FieldError>,
) -> Option<i32> {
    let value = value?;
    let number = value
        .as_i64()
        .and_then(|number| i32::try_from(number).ok())
        .filter(|number| range.contains(number));
    if number.is_none() {
        errors.push(FieldError::new(field, "INVALID"));
    }
    number
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn bands_accept_half_steps_only() {
        for good in [json!(0), json!(6), json!(6.0), json!(6.5), json!(9)] {
            let map = object(json!({"current_band": {"overall": good}}));
            assert!(parse_profile(&map).is_ok(), "{good}");
        }
        for bad in [json!(6.3), json!(9.5), json!(-1), json!("6"), json!(true)] {
            let map = object(json!({"current_band": {"overall": bad}}));
            let errors = parse_profile(&map).unwrap_err();
            assert_eq!(errors[0].field, "current_band.overall", "{bad}");
        }
    }

    #[test]
    fn stored_bands_round_trip() {
        let map = object(json!({"target_band": {"overall": 6.5, "writing": 6.0}}));
        let profile = parse_profile(&map).unwrap();
        let stored = profile.target_band.to_stored();
        assert_eq!(stored, json!({"overall": 6.5, "writing": 6}));
        assert_eq!(Bands::from_stored(&stored), profile.target_band);
    }

    #[test]
    fn dates_are_real_and_in_range() {
        assert!(parse_date("2026-02-28").is_some());
        for bad in [
            "2026-02-30",
            "soon",
            "2101-01-01",
            "2019-12-31",
            "2026-2-3",
            "2026-02-03T00",
        ] {
            assert!(parse_date(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn reminder_times() {
        assert!(is_reminder_time("00:00") && is_reminder_time("23:59"));
        for bad in ["24:00", "7:30", "12:60", "12-30", "ab:cd"] {
            assert!(!is_reminder_time(bad), "{bad}");
        }
    }

    #[test]
    fn settings_patch_rules() {
        assert!(parse_settings_patch(&object(json!({}))).is_err());
        assert!(parse_settings_patch(&object(json!({"theme": null}))).is_err());
        assert!(parse_settings_patch(&object(json!({"reminder_time": null}))).is_ok());
        let (next, names) = Settings::default().apply(&SettingsPatch {
            font_scale: Some(115),
            theme: Some("system".to_owned()),
            ..SettingsPatch::default()
        });
        assert_eq!(next.font_scale, 115);
        assert_eq!(names, ["settings.font_scale"]);
    }
}
