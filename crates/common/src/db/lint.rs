//! Rules for migration files, checked by a test over `services/*/migrations`.

use std::path::Path;

use super::Service;

const ALLOW_BREAKING_MARKER: &str = "-- allow-breaking:";
const FILE_NAME_TIMESTAMP_LEN: usize = 14;
const MIGRATIONS_DIR: &str = "migrations";
const SQL_SUFFIX: &str = ".sql";

/// Statements a migration may never contain, as lower-case token sequences.
const FORBIDDEN: [(&[&str], &str); 4] = [
    (&["set", "search_path"], "search-path"),
    (&["create", "schema"], "create-schema"),
    (&["create", "role"], "create-role"),
    (&["grant"], "grant"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub file: String,
    pub rule: &'static str,
}

/// `<14-digit UTC timestamp>_<snake_case>.sql`, nothing else.
pub fn check_file_name(name: &str) -> Result<(), &'static str> {
    let Some(stem) = name.strip_suffix(SQL_SUFFIX) else {
        return Err("file-name");
    };
    let Some((timestamp, description)) = stem.split_once('_') else {
        return Err("file-name");
    };
    let timestamp_ok =
        timestamp.len() == FILE_NAME_TIMESTAMP_LEN && timestamp.bytes().all(|b| b.is_ascii_digit());
    let mut chars = description.chars();
    let description_ok = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if timestamp_ok && description_ok {
        Ok(())
    } else {
        Err("file-name")
    }
}

pub fn check_contents(owner: Service, name: &str, sql: &str) -> Vec<Violation> {
    let allowed_breaking = has_allow_line(sql);
    let statements = statements_of(sql);
    let mut rules: Vec<&'static str> = Vec::new();
    for statement in &statements {
        let tokens = tokens_of(statement);
        for service in Service::all() {
            if service != owner && mentions_schema(&tokens, service.schema()) {
                push_once(&mut rules, "other-schema");
            }
        }
        if mentions_schema(&tokens, "public") {
            push_once(&mut rules, "public-schema");
        }
        for (sequence, rule) in FORBIDDEN {
            if contains_sequence(&tokens, sequence) {
                push_once(&mut rules, rule);
            }
        }
        if !allowed_breaking && is_breaking(&tokens) {
            push_once(&mut rules, "breaking-change");
        }
    }
    rules
        .into_iter()
        .map(|rule| Violation {
            file: name.to_owned(),
            rule,
        })
        .collect()
}

/// Checks every `<service>/migrations/*` file under `services_dir`; file names in the result
/// are relative to it. A `.gitkeep` is the only file allowed to break the name rule.
pub fn check_services_folder(services_dir: &Path) -> std::io::Result<Vec<Violation>> {
    let mut violations = Vec::new();
    let mut service_dirs: Vec<_> = std::fs::read_dir(services_dir)?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|entry| entry.path())
        .collect();
    service_dirs.sort();
    for service_dir in service_dirs {
        let Some(owner) = service_dir
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(Service::from_dir_name)
        else {
            continue;
        };
        let migrations = service_dir.join(MIGRATIONS_DIR);
        if !migrations.is_dir() {
            continue;
        }
        let mut files: Vec<_> = std::fs::read_dir(&migrations)?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|entry| entry.path())
            .collect();
        files.sort();
        for file in files {
            let Some(file_name) = file.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if file_name == ".gitkeep" {
                continue;
            }
            let relative = format!(
                "{}/{MIGRATIONS_DIR}/{file_name}",
                owner.migrations_dir_name()
            );
            if let Err(rule) = check_file_name(file_name) {
                violations.push(Violation {
                    file: relative,
                    rule,
                });
                continue;
            }
            let sql = std::fs::read_to_string(&file)?;
            violations.extend(check_contents(owner, &relative, &sql));
        }
    }
    Ok(violations)
}

fn push_once(rules: &mut Vec<&'static str>, rule: &'static str) {
    if !rules.contains(&rule) {
        rules.push(rule);
    }
}

fn has_allow_line(sql: &str) -> bool {
    sql.lines().any(|line| {
        line.trim()
            .strip_prefix(ALLOW_BREAKING_MARKER)
            .is_some_and(|reason| !reason.trim().is_empty())
    })
}

/// SQL without `--` comments, split at `;`.
fn statements_of(sql: &str) -> Vec<String> {
    let without_comments: String = sql
        .lines()
        .map(|line| line.split_once("--").map_or(line, |(code, _)| code))
        .collect::<Vec<_>>()
        .join("\n");
    without_comments
        .split(';')
        .map(str::to_owned)
        .filter(|statement| !statement.trim().is_empty())
        .collect()
}

/// Lower-case words; quotes and punctuation split words, a dot stays inside a word.
fn tokens_of(statement: &str) -> Vec<String> {
    statement
        .to_lowercase()
        .replace('"', "")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '.' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn mentions_schema(tokens: &[String], schema: &str) -> bool {
    let prefix = format!("{schema}.");
    tokens.iter().any(|token| token.starts_with(&prefix))
}

fn contains_sequence(tokens: &[String], sequence: &[&str]) -> bool {
    tokens.windows(sequence.len()).any(|window| {
        window
            .iter()
            .zip(sequence)
            .all(|(token, word)| token == word)
    })
}

fn is_breaking(tokens: &[String]) -> bool {
    let has = |sequence: &[&str]| contains_sequence(tokens, sequence);
    let alter_column_type = tokens
        .iter()
        .position(|token| token == "column")
        .is_some_and(|at| {
            has(&["alter", "column"]) && tokens[at..].iter().any(|token| token == "type")
        });
    has(&["drop", "table"]) || has(&["drop", "column"]) || has(&["rename"]) || alter_column_type
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t1_08_lint_file_names() {
        let good = [
            "20261126103000_create_users.sql",
            "20261126103001_add_index_2.sql",
        ];
        let bad = [
            "1_x.sql",
            "20261126103000_create_users.up.sql",
            "20261126103000_create_users.down.sql",
            "20261126103000_Create_Users.sql",
            "20261126103000_.sql",
            "20261126103000-create_users.sql",
            "2026112610300_create_users.sql",
            "20261126103000_create_users.txt",
            "20261126103000_create users.sql",
        ];
        for name in good {
            assert_eq!(check_file_name(name), Ok(()), "{name}");
        }
        for name in bad {
            assert!(check_file_name(name).is_err(), "{name}");
        }
    }

    fn rules(owner: Service, sql: &str) -> Vec<&'static str> {
        check_contents(owner, "20261126103000_x.sql", sql)
            .into_iter()
            .map(|violation| violation.rule)
            .collect()
    }

    #[test]
    fn t1_08_lint_clean_sql_passes() {
        let sql = "CREATE TABLE attempts (id uuid PRIMARY KEY, content_id uuid);\n\
                   CREATE INDEX attempts_content ON attempts (content_id);\n\
                   ALTER TABLE attempts ADD COLUMN score int;";
        assert_eq!(rules(Service::Practice, sql), Vec::<&str>::new());
        let own = "CREATE TABLE practice.attempts (id uuid);";
        assert_eq!(rules(Service::Practice, own), Vec::<&str>::new());
    }

    #[test]
    fn t1_08_lint_refuses_other_schemas_and_forbidden_statements() {
        let cases = [
            ("SELECT * FROM content.tests;", "other-schema"),
            ("SELECT * FROM \"content\".tests;", "other-schema"),
            ("SELECT * FROM ai_media.jobs;", "other-schema"),
            ("CREATE TABLE public.x (a int);", "public-schema"),
            ("SET search_path = public;", "search-path"),
            ("create schema extra;", "create-schema"),
            ("CREATE ROLE evil;", "create-role"),
            ("GRANT SELECT ON attempts TO someone;", "grant"),
        ];
        for (sql, rule) in cases {
            assert_eq!(rules(Service::Practice, sql), vec![rule], "{sql}");
        }
    }

    #[test]
    fn t1_08_lint_ignores_comments_and_longer_names() {
        let sql = "-- reads content.tests later\nCREATE TABLE discontent.x (a int);\n\
                   CREATE TABLE y (my_public.a int);";
        assert_eq!(rules(Service::Practice, sql), Vec::<&str>::new());
    }

    #[test]
    fn t1_08_lint_breaking_changes_need_an_allow_line() {
        let cases = [
            "DROP TABLE attempts;",
            "ALTER TABLE attempts DROP COLUMN score;",
            "ALTER TABLE attempts RENAME TO runs;",
            "ALTER TABLE attempts RENAME COLUMN a TO b;",
            "ALTER TABLE attempts ALTER COLUMN score TYPE bigint;",
            "alter table attempts alter column score set data type bigint;",
        ];
        for sql in cases {
            assert_eq!(
                rules(Service::Practice, sql),
                vec!["breaking-change"],
                "{sql}"
            );
            let allowed = format!("-- allow-breaking: old column unused since v3\n{sql}");
            assert_eq!(
                rules(Service::Practice, &allowed),
                Vec::<&str>::new(),
                "{sql}"
            );
        }
        let empty_reason = "-- allow-breaking:\nDROP TABLE attempts;";
        assert_eq!(
            rules(Service::Practice, empty_reason),
            vec!["breaking-change"]
        );
        let safe_type = "ALTER TABLE attempts ALTER COLUMN score SET DEFAULT 0;";
        assert_eq!(rules(Service::Practice, safe_type), Vec::<&str>::new());
    }

    #[test]
    fn t1_08_lint_the_real_folders_pass() {
        let services = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services");
        let violations = check_services_folder(&services).unwrap();
        assert_eq!(violations, Vec::new());
    }

    #[test]
    fn t1_08_lint_folder_reports_bad_files() {
        let dir = test_support::temp_dir::TempDir::new("lint").unwrap();
        let migrations = dir.path().join("practice").join("migrations");
        std::fs::create_dir_all(&migrations).unwrap();
        std::fs::write(migrations.join(".gitkeep"), "").unwrap();
        std::fs::write(
            migrations.join("20261126103000_ok.sql"),
            "CREATE TABLE a (b int);",
        )
        .unwrap();
        std::fs::write(migrations.join("bad.sql"), "SELECT 1;").unwrap();
        std::fs::write(
            migrations.join("20261126103001_peek.sql"),
            "SELECT * FROM content.tests;",
        )
        .unwrap();
        let violations = check_services_folder(dir.path()).unwrap();
        let found: Vec<_> = violations
            .iter()
            .map(|v| (v.file.as_str(), v.rule))
            .collect();
        assert_eq!(
            found,
            vec![
                (
                    "practice/migrations/20261126103001_peek.sql",
                    "other-schema"
                ),
                ("practice/migrations/bad.sql", "file-name"),
            ]
        );
    }
}
