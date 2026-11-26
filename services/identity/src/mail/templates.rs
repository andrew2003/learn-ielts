//! Mail text lives in `locales/<locale>.json`; no other file holds user-facing words.

use serde::Deserialize;

use super::MailError;
use crate::domain::otp::CODE_TTL_SECS;
use crate::domain::profile::Locale;

const VI: &str = include_str!("../../locales/vi.json");
const EN: &str = include_str!("../../locales/en.json");
const SECONDS_PER_MINUTE: i64 = 60;

#[derive(Deserialize)]
struct Template {
    subject: String,
    body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub subject: String,
    pub body: String,
}

/// Plain text only: no links, no tracking.
pub fn render(locale: Locale, code: &str) -> Result<Rendered, MailError> {
    let source = match locale {
        Locale::Vi => VI,
        Locale::En => EN,
    };
    let template: Template = serde_json::from_str(source).map_err(|_| MailError)?;
    let minutes = (CODE_TTL_SECS / SECONDS_PER_MINUTE).to_string();
    Ok(Rendered {
        subject: template.subject,
        body: template
            .body
            .replace("{code}", code)
            .replace("{minutes}", &minutes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_languages_render_the_code_and_the_lifetime() {
        for locale in [Locale::Vi, Locale::En] {
            let rendered = render(locale, "482913").unwrap();
            assert!(rendered.body.contains("482913"), "{locale:?}");
            assert!(rendered.body.contains("10"), "{locale:?}");
            assert!(!rendered.body.contains('{'), "{locale:?}");
            assert!(!rendered.subject.is_empty());
            assert!(!rendered.body.contains("http"), "no links");
        }
    }

    #[test]
    fn the_two_languages_differ() {
        assert_ne!(
            render(Locale::Vi, "000000").unwrap(),
            render(Locale::En, "000000").unwrap()
        );
    }
}
