//! `import.detect_tests`: the images of the contents pages go to a model, which lists the Tests
//! of the book. At most 12 pages, named by the caller and read from the import's own folder; no
//! other page is ever read here, so no other page can reach a model before the owner chose.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::adapters::AdapterSet;
use crate::adapters::llm::LlmRequest;
use crate::adapters::object_store::{KeyRules, ObjectStore};
use crate::adapters::structured::call_structured;
use crate::domain::codes::{JobCode, JobError};
use crate::domain::output::{JobOutput, Warning};
use crate::domain::page_input::{PageSources, read_page};
use crate::domain::pages::pdf_page_for_printed;
use crate::domain::prompts::prompt_for;
use crate::domain::shape::{Field, Shape};
use crate::worker::{JobContext, JobHandler};

pub const KIND: &str = "import.detect_tests";
pub const SCHEMA: &str = "book_tests@1";
pub const MAX_PAGES: usize = 12;
pub const MAX_MAP: usize = 600;
pub const MAX_TESTS: usize = 20;
const MAX_TOKENS: u32 = 2000;
pub const SKILLS: [&str; 4] = ["listening", "reading", "writing", "speaking"];

pub struct DetectTestsHandler {
    store: Arc<dyn ObjectStore>,
    adapters: Arc<AdapterSet>,
}

#[derive(Deserialize)]
struct PageRef {
    pdf_page: u32,
    image_key: String,
}

#[derive(Deserialize)]
struct MapEntry {
    pdf_page: u32,
    printed_number: String,
}

#[derive(Deserialize)]
struct Input {
    import_id: Uuid,
    pages: Vec<PageRef>,
    page_map: Vec<MapEntry>,
}

/// What the model must return.
pub fn shape() -> Shape {
    Shape::Object(vec![
        Field::required("title", Shape::nullable(Shape::Str { max_len: 200 })),
        Field::required(
            "tests",
            Shape::array(
                Shape::Object(vec![
                    Field::required("n", Shape::Int { min: 1, max: 99 }),
                    Field::required(
                        "printed_page",
                        Shape::nullable(Shape::Int { min: 1, max: 5000 }),
                    ),
                    Field::required("skills", Shape::array(Shape::Enum(SKILLS.to_vec()), 4)),
                ]),
                MAX_TESTS,
            ),
        ),
    ])
}

fn invalid() -> JobError {
    JobError::permanent(JobCode::InputInvalid)
}

fn media_type(key: &str) -> Option<&'static str> {
    let lower = key.to_ascii_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some("image/jpeg")
    } else if lower.ends_with(".png") {
        Some("image/png")
    } else {
        None
    }
}

impl DetectTestsHandler {
    pub fn new(store: Arc<dyn ObjectStore>, adapters: Arc<AdapterSet>) -> Self {
        Self { store, adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input: Input = serde_json::from_value(context.input.clone()).map_err(|_| invalid())?;
        let user = context.user_id.ok_or_else(invalid)?;
        let rules = KeyRules { user };
        if input.pages.is_empty() || input.pages.len() > MAX_PAGES || input.page_map.len() > MAX_MAP
        {
            return Err(invalid());
        }
        let mut kinds = Vec::with_capacity(input.pages.len());
        let mut numbers: Vec<u32> = Vec::new();
        for page in &input.pages {
            if page.pdf_page == 0 || numbers.contains(&page.pdf_page) {
                return Err(invalid());
            }
            numbers.push(page.pdf_page);
            if !rules.may_read_import(input.import_id, &page.image_key) {
                return Err(invalid());
            }
            kinds.push(media_type(&page.image_key).ok_or_else(invalid)?);
        }
        let profile = context
            .profile
            .clone()
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let client = self.adapters.llm_for(&profile)?;

        context.set_step("read_pages").await;
        let mut sources = PageSources::default();
        let mut parts = Vec::with_capacity(input.pages.len());
        for (page, media) in input.pages.iter().zip(kinds) {
            parts.push(
                read_page(
                    self.store.as_ref(),
                    &page.image_key,
                    media,
                    page.pdf_page,
                    &mut sources,
                )
                .await?,
            );
        }
        context.report_progress(30).await;

        context.set_step("read_contents").await;
        let system = prompt_for(KIND, profile.prompt_version)
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;
        let request = LlmRequest::new(&profile.model, &system, parts, MAX_TOKENS);
        let reply = call_structured(
            client.as_ref(),
            request,
            &shape(),
            &profile,
            context.attempt,
        )
        .await?;
        let mut output = reply.into_job_output(SCHEMA);
        output.meta.page_sources = Some(sources);
        if let Some(value) = output.output.take() {
            let map: Vec<(u32, String)> = input
                .page_map
                .iter()
                .map(|entry| (entry.pdf_page, entry.printed_number.clone()))
                .collect();
            let (value, warnings) = arrange(&value, &map);
            output.output = Some(value);
            output.warnings.extend(warnings);
        }
        tracing::info!(job_id = %context.id, pages = input.pages.len(), "the contents were read");
        Ok(output)
    }
}

/// Sorts the Tests by number, keeps the first of a repeated number, and adds the PDF page of
/// each printed page.
fn arrange(value: &Value, map: &[(u32, String)]) -> (Value, Vec<Warning>) {
    let mut warnings = Vec::new();
    let mut seen: Vec<i64> = Vec::new();
    let mut kept: Vec<Value> = Vec::new();
    let listed = value["tests"].as_array().cloned().unwrap_or_default();
    for (index, test) in listed.iter().enumerate() {
        let n = test["n"].as_i64().unwrap_or(0);
        if seen.contains(&n) {
            warnings.push(Warning {
                path: format!("tests[{index}]"),
                code: "DUPLICATE_TEST".to_owned(),
            });
            continue;
        }
        seen.push(n);
        kept.push(test.clone());
    }
    kept.sort_by_key(|test| test["n"].as_i64().unwrap_or(0));
    let tests: Vec<Value> = kept
        .iter()
        .enumerate()
        .map(|(index, test)| {
            let printed_page = test["printed_page"].as_i64();
            let pdf_page =
                printed_page.and_then(|printed| pdf_page_for_printed(map, &printed.to_string()));
            if printed_page.is_some() && pdf_page.is_none() {
                warnings.push(Warning {
                    path: format!("tests[{index}].pdf_page"),
                    code: "PAGE_NOT_FOUND".to_owned(),
                });
            }
            let mut skills: Vec<Value> = Vec::new();
            for skill in test["skills"].as_array().cloned().unwrap_or_default() {
                if !skills.contains(&skill) {
                    skills.push(skill);
                }
            }
            json!({
                "n": test["n"],
                "printed_page": test["printed_page"],
                "pdf_page": pdf_page,
                "skills": skills,
            })
        })
        .collect();
    (json!({"title": value["title"], "tests": tests}), warnings)
}

impl JobHandler for DetectTestsHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f01_r13_tests_are_sorted_and_a_repeated_number_keeps_the_first() {
        let value = json!({"title": null, "tests": [
            {"n": 2, "printed_page": 40, "skills": ["reading", "reading"]},
            {"n": 1, "printed_page": 8, "skills": ["listening"]},
            {"n": 2, "printed_page": 99, "skills": []},
        ]});
        let map = vec![(10, "8".to_owned()), (42, "40".to_owned())];
        let (arranged, warnings) = arrange(&value, &map);
        let tests = arranged["tests"].as_array().unwrap();
        assert_eq!(tests.len(), 2);
        assert_eq!(tests[0]["n"], 1);
        assert_eq!(tests[0]["pdf_page"], 10);
        assert_eq!(tests[1]["pdf_page"], 42);
        assert_eq!(tests[1]["skills"], json!(["reading"]));
        assert_eq!(
            warnings,
            vec![Warning {
                path: "tests[2]".to_owned(),
                code: "DUPLICATE_TEST".to_owned()
            }]
        );
    }

    #[test]
    fn f01_r13_an_unknown_printed_page_is_a_warning() {
        let value = json!({"title": "T", "tests": [{"n": 1, "printed_page": 7, "skills": []},
            {"n": 2, "printed_page": null, "skills": []}]});
        let (arranged, warnings) = arrange(&value, &[]);
        assert_eq!(arranged["tests"][0]["pdf_page"], Value::Null);
        assert_eq!(arranged["tests"][1]["pdf_page"], Value::Null);
        assert_eq!(
            warnings,
            vec![Warning {
                path: "tests[0].pdf_page".to_owned(),
                code: "PAGE_NOT_FOUND".to_owned()
            }]
        );
    }
}
