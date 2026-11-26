use crate::db::Service;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EventNameError {
    #[error("event name must be <service>.<object>.<past verb>.v<number>")]
    BadShape,
    #[error("event name {name} does not belong to service {service}")]
    WrongService { name: String, service: &'static str },
}

/// A validated `<service>.<object>.<past verb>.v<N>` name. It is also the NATS subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventName {
    full: String,
    version: u32,
}

impl EventName {
    pub fn parse(name: &str) -> Result<Self, EventNameError> {
        let tokens: Vec<&str> = name.split('.').collect();
        let [first, object, verb, version] = tokens.as_slice() else {
            return Err(EventNameError::BadShape);
        };
        let version = version
            .strip_prefix('v')
            .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|digits| digits.parse::<u32>().ok())
            .ok_or(EventNameError::BadShape)?;
        if [first, object, verb].iter().all(|token| is_word(token)) {
            Ok(Self {
                full: name.to_owned(),
                version,
            })
        } else {
            Err(EventNameError::BadShape)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.full
    }

    pub fn schema_version(&self) -> u32 {
        self.version
    }

    /// The first token must be the service's own name, or `<name>-<suffix>` for isolated test streams.
    pub fn check_service(&self, service: Service, root: &str) -> Result<(), EventNameError> {
        let first = self.full.split('.').next().unwrap_or_default();
        let own_name = service.migrations_dir_name();
        let root_is_valid = root == own_name
            || root
                .strip_prefix(own_name)
                .is_some_and(|rest| rest.starts_with('-'));
        if first == root && root_is_valid {
            Ok(())
        } else {
            Err(EventNameError::WrongService {
                name: self.full.clone(),
                service: own_name,
            })
        }
    }
}

fn is_word(token: &str) -> bool {
    let mut chars = token.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn good_names_parse_with_version() {
        for (name, version) in [
            ("identity.user.created.v1", 1),
            ("ai-media.job.completed.v1", 1),
            ("practice.attempt.graded.v12", 12),
            ("content.user-data.erased.v1", 1),
        ] {
            assert_eq!(EventName::parse(name).unwrap().schema_version(), version);
        }
    }

    #[test]
    fn bad_names_are_refused() {
        for name in [
            "",
            "identity.user.created",
            "identity.user.created.v",
            "identity.user.created.1",
            "identity.User.Created.v1",
            "identity.user.created.v1.extra",
            "identity..created.v1",
            "identity.user.created.v1x",
            "1identity.user.created.v1",
            "identity.user.cre ated.v1",
        ] {
            assert_eq!(
                EventName::parse(name),
                Err(EventNameError::BadShape),
                "{name}"
            );
        }
    }

    #[test]
    fn service_must_own_the_first_token() {
        let name = EventName::parse("content.test.completed.v1").unwrap();
        assert!(name.check_service(Service::Content, "content").is_ok());
        assert!(name.check_service(Service::Identity, "identity").is_err());
        assert!(name.check_service(Service::Identity, "content").is_err());
        let test_root = EventName::parse("identity-ab12.user.created.v1").unwrap();
        assert!(
            test_root
                .check_service(Service::Identity, "identity-ab12")
                .is_ok()
        );
        assert!(
            test_root
                .check_service(Service::Content, "identity-ab12")
                .is_err()
        );
        let ai = EventName::parse("ai-media.job.failed.v1").unwrap();
        assert!(ai.check_service(Service::AiMedia, "ai-media").is_ok());
    }
}
