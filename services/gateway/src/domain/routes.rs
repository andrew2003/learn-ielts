//! The route table: which service owns which path under `/api/v1`. Data, longest match first.

pub const API_PREFIX: &str = "/api/v1/";
const ADMIN: &str = "admin";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Upstream {
    Identity,
    Content,
    Practice,
    Learning,
    AiMedia,
}

impl Upstream {
    pub const ALL: [Self; 5] = [
        Self::Identity,
        Self::Content,
        Self::Practice,
        Self::Learning,
        Self::AiMedia,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Content => "content",
            Self::Practice => "practice",
            Self::Learning => "learning",
            Self::AiMedia => "ai-media",
        }
    }
}

/// What the gateway does with a path under `/api/v1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// `GET /api/v1/meta`, answered by the gateway.
    Meta,
    /// `GET /api/v1/events`, the server-sent event stream.
    Events,
    Service(Upstream),
    NotFound,
}

#[derive(Debug, Clone, Copy)]
enum Part {
    Lit(&'static str),
    Any,
}

use Part::{Any, Lit};

struct Rule {
    parts: &'static [Part],
    /// `true`: the path must have exactly these parts. `false`: anything below also matches.
    exact: bool,
    upstream: Upstream,
}

const fn rule(parts: &'static [Part], exact: bool, upstream: Upstream) -> Rule {
    Rule {
        parts,
        exact,
        upstream,
    }
}

const fn tree(parts: &'static [Part], upstream: Upstream) -> Rule {
    rule(parts, false, upstream)
}

const fn only(parts: &'static [Part], upstream: Upstream) -> Rule {
    rule(parts, true, upstream)
}

/// The table of the gateway API document. The rule with the most parts that matches wins, so
/// the order of the rows does not decide; a test pins the cases that depend on it.
const RULES: &[Rule] = &[
    tree(&[Lit("auth")], Upstream::Identity),
    tree(&[Lit("me")], Upstream::Identity),
    tree(&[Lit("support-requests")], Upstream::Identity),
    tree(&[Lit(ADMIN), Lit("users")], Upstream::Identity),
    tree(&[Lit(ADMIN), Lit("groups")], Upstream::Identity),
    tree(&[Lit(ADMIN), Lit("support-requests")], Upstream::Identity),
    tree(&[Lit("uploads")], Upstream::Content),
    tree(&[Lit("imports")], Upstream::Content),
    tree(&[Lit("test-sets")], Upstream::Content),
    tree(&[Lit("tests")], Upstream::Content),
    tree(&[Lit("sections")], Upstream::Content),
    tree(&[Lit("questions")], Upstream::Content),
    tree(&[Lit("media")], Upstream::Content),
    tree(&[Lit("composites")], Upstream::Content),
    tree(&[Lit("content-reports")], Upstream::Content),
    only(&[Lit("taxonomy")], Upstream::Content),
    tree(&[Lit("source-suggestions")], Upstream::Content),
    tree(&[Lit("trash"), Lit("tests")], Upstream::Content),
    tree(&[Lit(ADMIN), Lit("content")], Upstream::Content),
    tree(&[Lit(ADMIN), Lit("sources")], Upstream::Content),
    tree(
        &[Lit("attempts"), Any, Lit("diagnoses")],
        Upstream::Learning,
    ),
    tree(&[Lit("attempts")], Upstream::Practice),
    tree(&[Lit("history")], Upstream::Practice),
    only(&[Lit("sync"), Lit("attempts")], Upstream::Practice),
    tree(&[Lit("submissions")], Upstream::Practice),
    tree(&[Lit("recordings")], Upstream::Practice),
    tree(&[Lit("speaking")], Upstream::Practice),
    tree(&[Lit("speaking-sessions")], Upstream::Practice),
    tree(&[Lit(ADMIN), Lit("band-tables")], Upstream::Practice),
    tree(&[Lit(ADMIN), Lit("regrades")], Upstream::Practice),
    tree(&[Lit(ADMIN), Lit("attempts")], Upstream::Practice),
    tree(&[Lit("errors")], Upstream::Learning),
    tree(&[Lit("error-patterns")], Upstream::Learning),
    tree(&[Lit("cards")], Upstream::Learning),
    tree(&[Lit("collocations")], Upstream::Learning),
    only(&[Lit("study-plan")], Upstream::Learning),
    tree(&[Lit("reviews")], Upstream::Learning),
    tree(&[Lit("decks")], Upstream::Learning),
    tree(&[Lit("dictionary")], Upstream::Learning),
    tree(&[Lit("games")], Upstream::Learning),
    tree(&[Lit("grammar")], Upstream::Learning),
    tree(&[Lit("daily-session")], Upstream::Learning),
    tree(&[Lit("guided-sessions")], Upstream::Learning),
    tree(&[Lit("listening")], Upstream::Learning),
    tree(&[Lit("activity")], Upstream::Learning),
    tree(&[Lit("progress")], Upstream::Learning),
    tree(&[Lit("streak")], Upstream::Learning),
    tree(&[Lit("rewards")], Upstream::Learning),
    tree(&[Lit("notifications")], Upstream::Learning),
    tree(&[Lit("reports")], Upstream::Learning),
    tree(&[Lit("sync")], Upstream::Learning),
    tree(&[Lit(ADMIN), Lit("learning")], Upstream::Learning),
    tree(&[Lit("jobs")], Upstream::AiMedia),
    tree(&[Lit("voices")], Upstream::AiMedia),
    tree(&[Lit(ADMIN), Lit("ai")], Upstream::AiMedia),
    tree(&[Lit(ADMIN), Lit("voices")], Upstream::AiMedia),
];

fn matches(rule: &Rule, segments: &[&str]) -> bool {
    if segments.len() < rule.parts.len() || (rule.exact && segments.len() != rule.parts.len()) {
        return false;
    }
    rule.parts
        .iter()
        .zip(segments)
        .all(|(part, segment)| match part {
            Lit(name) => name == segment,
            Any => !segment.is_empty(),
        })
}

fn audit_target(service: &str) -> Option<Upstream> {
    Upstream::ALL
        .into_iter()
        .find(|upstream| upstream.name() == service)
}

/// Path below `/api/v1/` (no leading slash), or `None` when the path is not under it.
pub fn below_api(path: &str) -> Option<&str> {
    path.strip_prefix(API_PREFIX)
}

/// The owner of `path`, the whole request path including `/api/v1/`.
pub fn resolve(path: &str) -> Target {
    let Some(rest) = below_api(path) else {
        return Target::NotFound;
    };
    let segments: Vec<&str> = rest.split('/').filter(|part| !part.is_empty()).collect();
    match segments.as_slice() {
        ["meta"] => return Target::Meta,
        ["events"] => return Target::Events,
        [ADMIN, "audit", service] => {
            return audit_target(service).map_or(Target::NotFound, Target::Service);
        }
        _ => {}
    }
    RULES
        .iter()
        .filter(|rule| matches(rule, &segments))
        .max_by_key(|rule| rule.parts.len())
        .map_or(Target::NotFound, |rule| Target::Service(rule.upstream))
}

/// True for `/api/v1/admin` and everything below it.
pub fn is_admin(path: &str) -> bool {
    below_api(path).is_some_and(|rest| rest == ADMIN || rest.starts_with("admin/"))
}

/// Routes that need no token.
pub fn is_public(method: &str, path: &str) -> bool {
    matches!(
        (method, below_api(path)),
        (
            "POST",
            Some("auth/otp" | "auth/otp/verify" | "auth/refresh")
        ) | ("GET", Some("meta"))
    )
}

/// A name for the access log: the route group, never the raw path.
pub fn log_group(path: &str) -> &'static str {
    match path {
        "/health" => return "health",
        "/ready" => return "ready",
        _ => {}
    }
    let Some(rest) = below_api(path) else {
        return "unknown";
    };
    let first = rest.split('/').next().unwrap_or_default();
    if first == ADMIN {
        return "admin";
    }
    match resolve(path) {
        Target::Meta => "meta",
        Target::Events => "events",
        Target::Service(upstream) => upstream.name(),
        Target::NotFound => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upstream(path: &str) -> Option<&'static str> {
        match resolve(path) {
            Target::Service(upstream) => Some(upstream.name()),
            _ => None,
        }
    }

    #[test]
    fn longest_match_decides() {
        let table = [
            ("/api/v1/auth/otp", Some("identity")),
            ("/api/v1/me", Some("identity")),
            ("/api/v1/me/devices/1", Some("identity")),
            ("/api/v1/admin/users/1", Some("identity")),
            ("/api/v1/admin/support-requests", Some("identity")),
            ("/api/v1/admin/content/tests", Some("content")),
            ("/api/v1/tests/1", Some("content")),
            ("/api/v1/taxonomy", Some("content")),
            ("/api/v1/trash/tests/1/restore", Some("content")),
            ("/api/v1/trash/cards", None),
            ("/api/v1/attempts", Some("practice")),
            ("/api/v1/attempts/x", Some("practice")),
            ("/api/v1/attempts/x/diagnoses", Some("learning")),
            ("/api/v1/attempts/x/diagnoses/1/more", Some("learning")),
            ("/api/v1/attempts/x/responses", Some("practice")),
            ("/api/v1/sync/attempts", Some("practice")),
            ("/api/v1/sync/cards", Some("learning")),
            ("/api/v1/sync", Some("learning")),
            ("/api/v1/admin/attempts/1", Some("practice")),
            ("/api/v1/admin/regrades", Some("practice")),
            ("/api/v1/study-plan", Some("learning")),
            ("/api/v1/notifications/1", Some("learning")),
            ("/api/v1/jobs/1", Some("ai-media")),
            ("/api/v1/admin/ai/profiles", Some("ai-media")),
            ("/api/v1/admin/audit/identity", Some("identity")),
            ("/api/v1/admin/audit/learning", Some("learning")),
            ("/api/v1/admin/audit/nobody", None),
            ("/api/v1/nope", None),
            ("/api/v1/admin/nope", None),
            ("/api/v1/answers", None),
            ("/api/v1/attempts/x/answers", Some("practice")),
            ("/internal/v1/jwks", None),
            ("/api/v1", None),
            ("/api/v1/", None),
        ];
        for (path, expected) in table {
            assert_eq!(upstream(path), expected, "{path}");
        }
    }

    #[test]
    fn exact_rows_do_not_swallow_deeper_paths() {
        assert_eq!(upstream("/api/v1/taxonomy/x"), None);
        assert_eq!(upstream("/api/v1/study-plan/x"), None);
        assert_eq!(upstream("/api/v1/sync/attempts/x"), Some("learning"));
    }

    #[test]
    fn own_routes() {
        assert_eq!(resolve("/api/v1/meta"), Target::Meta);
        assert_eq!(resolve("/api/v1/events"), Target::Events);
        assert_eq!(resolve("/api/v1/events/x"), Target::NotFound);
    }

    #[test]
    fn admin_and_public_classification() {
        assert!(is_admin("/api/v1/admin"));
        assert!(is_admin("/api/v1/admin/users"));
        assert!(!is_admin("/api/v1/administrator"));
        assert!(!is_admin("/api/v1/me"));
        assert!(is_public("POST", "/api/v1/auth/otp"));
        assert!(is_public("POST", "/api/v1/auth/otp/verify"));
        assert!(is_public("POST", "/api/v1/auth/refresh"));
        assert!(is_public("GET", "/api/v1/meta"));
        assert!(!is_public("GET", "/api/v1/auth/otp"));
        assert!(!is_public("POST", "/api/v1/auth/logout"));
        assert!(!is_public("GET", "/api/v1/me"));
    }

    /// Every `/api/v1` path of every contract file reaches a service or the gateway itself.
    #[test]
    fn f10_r03_every_contract_path_has_a_route() {
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/api/openapi");
        let mut files: Vec<_> = std::fs::read_dir(&folder)
            .expect("contract folder")
            .map(|entry| entry.expect("contract entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "yaml"))
            .collect();
        files.sort();
        assert!(!files.is_empty());
        let mut missing = Vec::new();
        let mut seen = 0;
        for file in files {
            let text = std::fs::read_to_string(&file).expect("contract file");
            for line in text.lines() {
                let Some(path) = line
                    .strip_prefix("  ")
                    .and_then(|rest| rest.strip_suffix(':'))
                    .filter(|path| path.starts_with("/api/v1"))
                else {
                    continue;
                };
                seen += 1;
                let concrete = path.replace(['{', '}'], "");
                if resolve(&concrete) == Target::NotFound {
                    missing.push(format!("{}: {path}", file.display()));
                }
            }
        }
        assert!(seen > 0);
        assert!(missing.is_empty(), "no route for {missing:#?}");
    }

    #[test]
    fn log_group_never_holds_ids() {
        assert_eq!(log_group("/api/v1/attempts/0192f1a0/responses"), "practice");
        assert_eq!(log_group("/api/v1/admin/users/1"), "admin");
        assert_eq!(log_group("/internal/v1/jwks"), "unknown");
        assert_eq!(log_group("/health"), "health");
    }
}
