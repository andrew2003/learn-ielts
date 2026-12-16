//! `import.page_roles`: the images of up to 12 pages go to a model, which says what each page is
//! (cover, insert, Listening questions, answer key, transcript, Reading, Writing, Speaking, other). Only the pages the caller
//! names are read, from the import's own folder.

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
use crate::domain::output::{JobOutput, NEEDS_CHECK, Warning};
use crate::domain::page_input::{PageSources, read_page};
use crate::domain::prompts::prompt_for;
use crate::domain::shape::{Field, Shape};
use crate::worker::{JobContext, JobHandler};

pub const KIND: &str = "import.page_roles";
pub const SCHEMA: &str = "page_roles@1";
pub const MAX_PAGES: usize = 12;
const MAX_TOKENS: u32 = 1500;
const MAX_ENTRIES: usize = 2 * MAX_PAGES;
pub const ROLES: [&str; 9] = [
    "cover",
    "insert",
    "listening_questions",
    "listening_answers",
    "listening_transcript",
    "reading",
    "writing",
    "speaking",
    "other",
];
const FALLBACK_ROLE: &str = "other";

pub struct PageRolesHandler {
    store: Arc<dyn ObjectStore>,
    adapters: Arc<AdapterSet>,
}

#[derive(Deserialize)]
struct PageRef {
    pdf_page: u32,
    image_key: String,
}

#[derive(Deserialize)]
struct Input {
    import_id: Uuid,
    pages: Vec<PageRef>,
}

/// What the model must return. A role outside the nine words is mapped afterwards, not refused,
/// so one odd page does not cost the answer for all the others.
pub fn shape() -> Shape {
    Shape::Object(vec![Field::required(
        "pages",
        Shape::array(
            Shape::Object(vec![
                Field::required(
                    "index",
                    Shape::Int {
                        min: 0,
                        max: 100_000,
                    },
                ),
                Field::required("role", Shape::Str { max_len: 60 }),
            ]),
            MAX_ENTRIES,
        ),
    )])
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

impl PageRolesHandler {
    pub fn new(store: Arc<dyn ObjectStore>, adapters: Arc<AdapterSet>) -> Self {
        Self { store, adapters }
    }

    async fn run_job(&self, context: &JobContext) -> Result<JobOutput, JobError> {
        let input: Input = serde_json::from_value(context.input.clone()).map_err(|_| invalid())?;
        let user = context.user_id.ok_or_else(invalid)?;
        let rules = KeyRules { user };
        if input.pages.is_empty() || input.pages.len() > MAX_PAGES {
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
        let system = prompt_for(KIND, profile.prompt_version)
            .ok_or_else(|| JobError::permanent(JobCode::Internal))?;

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

        context.set_step("name_roles").await;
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
            let (value, warnings) = arrange(&value, &numbers);
            output.output = Some(value);
            output.warnings.extend(warnings);
        }
        tracing::info!(job_id = %context.id, pages = input.pages.len(), "the page roles were read");
        Ok(output)
    }
}

/// One entry per input page, sorted by PDF page. A page the model left out, or gave a role
/// outside the list, becomes `other` with `NEEDS_CHECK`. An index that names no input page is
/// dropped.
fn arrange(value: &Value, numbers: &[u32]) -> (Value, Vec<Warning>) {
    let mut roles: Vec<Option<String>> = vec![None; numbers.len()];
    let mut odd = vec![false; numbers.len()];
    for entry in value["pages"].as_array().cloned().unwrap_or_default() {
        let slot = entry["index"]
            .as_u64()
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| index.checked_sub(1))
            .filter(|index| *index < numbers.len());
        let Some(slot) = slot else { continue };
        if roles[slot].is_some() {
            continue;
        }
        match entry["role"].as_str() {
            Some(role) if ROLES.contains(&role) => roles[slot] = Some(role.to_owned()),
            _ => {
                roles[slot] = Some(FALLBACK_ROLE.to_owned());
                odd[slot] = true;
            }
        }
    }
    let mut rows: Vec<(u32, String, bool)> = numbers
        .iter()
        .zip(roles)
        .zip(odd)
        .map(|((number, role), odd)| match role {
            Some(role) => (*number, role, odd),
            None => (*number, FALLBACK_ROLE.to_owned(), true),
        })
        .collect();
    rows.sort_by_key(|row| row.0);
    let warnings = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.2)
        .map(|(index, _)| Warning {
            path: format!("pages[{index}].role"),
            code: NEEDS_CHECK.to_owned(),
        })
        .collect();
    let pages: Vec<Value> = rows
        .iter()
        .map(|(page, role, _)| json!({"pdf_page": page, "role": role}))
        .collect();
    (json!({"pages": pages}), warnings)
}

impl JobHandler for PageRolesHandler {
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<JobOutput, JobError>> {
        Box::pin(self.run_job(context))
    }
}
