//! Email addresses: trimmed and lower-cased, never folded further (no plus-address rules).

pub const MAX_EMAIL_LEN: usize = 254;
const MAX_LOCAL_LEN: usize = 64;
const MAX_LABEL_LEN: usize = 63;
const LOCAL_SPECIALS: &str = "!#$%&'*+/=?^_`{|}~-.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidEmail;

/// Returns the address as it is stored, or `InvalidEmail`.
pub fn normalize(raw: &str) -> Result<String, InvalidEmail> {
    let email = raw.trim().to_lowercase();
    if email.is_empty() || email.len() > MAX_EMAIL_LEN {
        return Err(InvalidEmail);
    }
    let (local, domain) = email.split_once('@').ok_or(InvalidEmail)?;
    if local_is_valid(local) && domain_is_valid(domain) {
        Ok(email)
    } else {
        Err(InvalidEmail)
    }
}

fn local_is_valid(local: &str) -> bool {
    !local.is_empty()
        && local.len() <= MAX_LOCAL_LEN
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || LOCAL_SPECIALS.contains(c))
}

fn domain_is_valid(domain: &str) -> bool {
    let labels: Vec<&str> = domain.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= MAX_LABEL_LEN
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        && labels
            .last()
            .is_some_and(|tld| tld.len() >= 2 && tld.chars().any(|c| c.is_ascii_alphabetic()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn good_addresses_are_trimmed_and_lower_cased() {
        let table = [
            ("a@b.test", "a@b.test"),
            (
                "  Learner+IELTS@Example.COM \n",
                "learner+ielts@example.com",
            ),
            ("first.last@sub.example.org", "first.last@sub.example.org"),
            ("o'brien@example.ie", "o'brien@example.ie"),
        ];
        for (raw, expected) in table {
            assert_eq!(normalize(raw).as_deref(), Ok(expected), "{raw}");
        }
    }

    #[test]
    fn plus_part_is_kept() {
        assert_eq!(normalize("a+1@b.test").as_deref(), Ok("a+1@b.test"));
        assert_ne!(normalize("a+1@b.test"), normalize("a@b.test"));
    }

    #[test]
    fn bad_addresses_are_refused() {
        let long_local = format!("{}@b.test", "a".repeat(65));
        let long_total = format!("a@{}.test", "b".repeat(250));
        let table = [
            "",
            "   ",
            "nonsense",
            "a@",
            "@b.test",
            "a@b",
            "a@@b.test",
            "a b@c.test",
            ".a@b.test",
            "a.@b.test",
            "a..b@c.test",
            "a@-b.test",
            "a@b-.test",
            "a@b..test",
            "a@b.t",
            "a@b.1",
            "\u{e9}@b.test",
            "a@b.t\u{e9}st",
            "a@b.test,c@d.test",
            &long_local,
            &long_total,
        ];
        for raw in table {
            assert_eq!(normalize(raw), Err(InvalidEmail), "{raw:?}");
        }
    }
}
