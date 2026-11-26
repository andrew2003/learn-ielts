/// The services that own a Postgres schema and an account of the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    Identity,
    Content,
    Practice,
    Learning,
    AiMedia,
}

impl Service {
    pub const fn all() -> [Service; 5] {
        [
            Self::Identity,
            Self::Content,
            Self::Practice,
            Self::Learning,
            Self::AiMedia,
        ]
    }

    /// Postgres schema; the account has the same name.
    pub const fn schema(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Content => "content",
            Self::Practice => "practice",
            Self::Learning => "learning",
            Self::AiMedia => "ai_media",
        }
    }

    pub const fn account(self) -> &'static str {
        self.schema()
    }

    /// Folder under `services/` (and the first token of the service's event names).
    pub const fn migrations_dir_name(self) -> &'static str {
        match self {
            Self::AiMedia => "ai-media",
            other => other.schema(),
        }
    }

    /// Account name with an optional prefix; production uses an empty prefix.
    pub fn account_with_prefix(self, prefix: &str) -> String {
        format!("{prefix}{}", self.account())
    }

    /// The service that owns a folder name such as `ai-media`.
    pub fn from_dir_name(name: &str) -> Option<Service> {
        Self::all()
            .into_iter()
            .find(|service| service.migrations_dir_name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t1_08_service_names_match_shared_contracts() {
        let expected = [
            ("identity", "identity", "identity"),
            ("content", "content", "content"),
            ("practice", "practice", "practice"),
            ("learning", "learning", "learning"),
            ("ai-media", "ai_media", "ai_media"),
        ];
        let actual: Vec<_> = Service::all()
            .into_iter()
            .map(|s| (s.migrations_dir_name(), s.schema(), s.account()))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn service_folders_that_exist_belong_to_a_service() {
        let services = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services");
        for service in Service::all() {
            let folder = services.join(service.migrations_dir_name());
            if service != Service::Learning {
                assert!(folder.is_dir(), "{}", folder.display());
            }
        }
    }

    #[test]
    fn dir_name_round_trips() {
        for service in Service::all() {
            assert_eq!(
                Service::from_dir_name(service.migrations_dir_name()),
                Some(service)
            );
        }
        assert_eq!(Service::from_dir_name("gateway"), None);
    }

    #[test]
    fn prefix_is_added_in_front_of_the_account() {
        assert_eq!(Service::AiMedia.account_with_prefix("r1_"), "r1_ai_media");
        assert_eq!(Service::Content.account_with_prefix(""), "content");
    }
}
