//! Validation of what a person may send about themself and their device.

use common::problem::FieldError;

pub const MAX_DISPLAY_NAME_CHARS: usize = 60;
pub const MAX_DEVICE_NAME_CHARS: usize = 100;
pub const MAX_DEVICE_FIELD_CHARS: usize = 40;

/// Learner and staff are separate accounts; a sign-in code is for one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountType {
    Learner,
    Staff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    Vi,
    En,
}

impl AccountType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Learner => "learner",
            Self::Staff => "staff",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "learner" => Some(Self::Learner),
            "staff" => Some(Self::Staff),
            _ => None,
        }
    }
}

impl Locale {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vi => "vi",
            Self::En => "en",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "vi" => Some(Self::Vi),
            "en" => Some(Self::En),
            _ => None,
        }
    }
}

/// Trimmed name of 1 to 60 characters.
pub fn display_name(raw: &str) -> Result<String, FieldError> {
    let name = raw.trim();
    let length = name.chars().count();
    if (1..=MAX_DISPLAY_NAME_CHARS).contains(&length) {
        Ok(name.to_owned())
    } else {
        Err(FieldError::new("display_name", "INVALID"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub name: String,
    pub platform: String,
    pub app_version: String,
}

pub fn device_info(
    name: &str,
    platform: &str,
    app_version: &str,
) -> Result<DeviceInfo, Vec<FieldError>> {
    let mut errors = Vec::new();
    let name = name.trim();
    if !(1..=MAX_DEVICE_NAME_CHARS).contains(&name.chars().count()) {
        errors.push(FieldError::new("device.name", "INVALID"));
    }
    let platform = platform.trim();
    if !(1..=MAX_DEVICE_FIELD_CHARS).contains(&platform.chars().count()) {
        errors.push(FieldError::new("device.platform", "INVALID"));
    }
    let app_version = app_version.trim();
    if !(1..=MAX_DEVICE_FIELD_CHARS).contains(&app_version.chars().count()) {
        errors.push(FieldError::new("device.app_version", "INVALID"));
    }
    if errors.is_empty() {
        Ok(DeviceInfo {
            name: name.to_owned(),
            platform: platform.to_owned(),
            app_version: app_version.to_owned(),
        })
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_name_is_trimmed_and_limited_by_characters() {
        assert_eq!(display_name("  Lan  ").as_deref(), Ok("Lan"));
        assert!(display_name(&"\u{1ee9}".repeat(60)).is_ok());
        for bad in ["", "   ", &"x".repeat(61), &"\u{1ee9}".repeat(61)] {
            assert_eq!(
                display_name(bad),
                Err(FieldError::new("display_name", "INVALID"))
            );
        }
    }

    #[test]
    fn device_info_reports_each_bad_field() {
        assert!(device_info("Chrome on Linux", "web", "0.1.0").is_ok());
        let errors = device_info("", "w".repeat(41).as_str(), " ").unwrap_err();
        let fields: Vec<_> = errors.iter().map(|e| e.field.as_str()).collect();
        assert_eq!(
            fields,
            ["device.name", "device.platform", "device.app_version"]
        );
        assert!(device_info(&"n".repeat(100), "web", "1").is_ok());
        assert!(device_info(&"n".repeat(101), "web", "1").is_err());
    }

    #[test]
    fn locale_round_trip() {
        assert_eq!(Locale::parse("vi"), Some(Locale::Vi));
        assert_eq!(Locale::parse("EN"), None);
        assert_eq!(Locale::En.as_str(), "en");
    }
}
