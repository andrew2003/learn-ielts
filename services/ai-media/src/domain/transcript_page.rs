//! The transcript of a Listening test read page by page: what a model may return for one page,
//! and the joining of the pages into parts, sentences and the evidence of each question. The
//! book text is never changed here beyond trimming and collapsing white space.

use serde::Deserialize;
use serde_json::{Value, json};

use super::output::{NEEDS_CHECK, Warning};
use super::shape::{Field, Shape};

pub const KIND: &str = "import.transcript";
pub const SCHEMA: &str = "transcript@1";
pub const MAX_SENTENCES_PER_PAGE: usize = 150;
pub const MAX_QUESTIONS: i64 = 40;

pub const PART_ORDER: &str = "PART_ORDER";
pub const PART_MISMATCH: &str = "PART_MISMATCH";
pub const MARGIN_OUT_OF_RANGE: &str = "MARGIN_OUT_OF_RANGE";
pub const UNDERLINE_UNSURE: &str = "UNDERLINE_UNSURE";
pub const NO_EVIDENCE: &str = "NO_EVIDENCE";

/// What the model must return for one page. Numbers are read loosely here; the code judges them.
pub fn page_shape() -> Shape {
    Shape::Object(vec![Field::required(
        "sentences",
        Shape::array(
            Shape::Object(vec![
                Field::required("text", Shape::Str { max_len: 1500 }),
                Field::required("speaker", Shape::nullable(Shape::Str { max_len: 40 })),
                Field::required("underlined", Shape::Bool),
                Field::required(
                    "margin_numbers",
                    Shape::array(Shape::Int { min: 0, max: 9999 }, 8),
                ),
                Field::required(
                    "part_starts",
                    Shape::nullable(Shape::Int { min: 0, max: 9999 }),
                ),
            ]),
            MAX_SENTENCES_PER_PAGE,
        ),
    )])
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawSentence {
    pub text: String,
    pub speaker: Option<String>,
    pub underlined: bool,
    pub margin_numbers: Vec<i64>,
    pub part_starts: Option<i64>,
}

/// One page after the model: its sentences, or `None` when the reply never fitted the shape.
#[derive(Debug, Clone)]
pub struct PageRead {
    pub pdf_page: u32,
    pub sentences: Option<Vec<RawSentence>>,
}

/// Takes the sentences out of a reply that passed `page_shape`.
pub fn sentences_of(value: &Value) -> Option<Vec<RawSentence>> {
    serde_json::from_value(value.get("sentences")?.clone()).ok()
}

struct Kept {
    part: i64,
    seq: usize,
    speaker: Option<String>,
    text: String,
    underlined: bool,
    margin_numbers: Vec<i64>,
    pdf_page: u32,
}

fn warn(warnings: &mut Vec<Warning>, path: String, code: &str) {
    warnings.push(Warning {
        path,
        code: code.to_owned(),
    });
}

/// Joins the pages, in reading order, into the `transcript@1` output.
pub fn join_pages(pages: &[PageRead]) -> (Value, Vec<Warning>) {
    let mut warnings = Vec::new();
    let mut parts: Vec<(i64, Vec<Kept>)> = Vec::new();
    let mut pages_failed: Vec<u32> = Vec::new();
    let mut current: i64 = 1;
    for (page_index, page) in pages.iter().enumerate() {
        let Some(sentences) = &page.sentences else {
            pages_failed.push(page.pdf_page);
            warn(&mut warnings, format!("pages[{page_index}]"), NEEDS_CHECK);
            continue;
        };
        for raw in sentences {
            let text = raw.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.is_empty() {
                continue;
            }
            let mut bad_order = false;
            if let Some(start) = raw.part_starts {
                if (1..=4).contains(&start) && start >= current {
                    current = start;
                } else {
                    bad_order = true;
                }
            }
            if parts.last().is_none_or(|(part, _)| *part != current) {
                parts.push((current, Vec::new()));
            }
            let path = parts.last().map_or_else(String::new, |(_, list)| {
                format!("parts[{}].sentences[{}]", parts.len() - 1, list.len())
            });
            if bad_order {
                warn(&mut warnings, path.clone(), PART_ORDER);
            }
            let mut numbers: Vec<i64> = Vec::new();
            let mut out_of_range = false;
            for number in &raw.margin_numbers {
                if (1..=MAX_QUESTIONS).contains(number) {
                    if !numbers.contains(number) {
                        numbers.push(*number);
                    }
                } else {
                    out_of_range = true;
                }
            }
            numbers.sort_unstable();
            if out_of_range {
                warn(&mut warnings, path.clone(), MARGIN_OUT_OF_RANGE);
            }
            if numbers.iter().any(|n| (n - 1) / 10 + 1 != current) {
                warn(&mut warnings, path, PART_MISMATCH);
            }
            if let Some((_, list)) = parts.last_mut() {
                let seq = list.len() + 1;
                list.push(Kept {
                    part: current,
                    seq,
                    speaker: raw
                        .speaker
                        .as_ref()
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty()),
                    text,
                    underlined: raw.underlined,
                    margin_numbers: numbers,
                    pdf_page: page.pdf_page,
                });
            }
        }
    }

    let mut evidence: Vec<Value> = Vec::new();
    let mut missing: Vec<i64> = Vec::new();
    for question in 1..=MAX_QUESTIONS {
        let all: Vec<&Kept> = parts
            .iter()
            .flat_map(|(_, list)| list.iter())
            .filter(|s| s.margin_numbers.contains(&question))
            .collect();
        if all.is_empty() {
            warn(
                &mut warnings,
                format!("missing_evidence[{}]", missing.len()),
                NO_EVIDENCE,
            );
            missing.push(question);
            continue;
        }
        let underlined: Vec<&Kept> = all.iter().copied().filter(|s| s.underlined).collect();
        let certain = !underlined.is_empty();
        let chosen = if certain { underlined } else { all };
        if !certain {
            warn(
                &mut warnings,
                format!("evidence[{}]", evidence.len()),
                UNDERLINE_UNSURE,
            );
        }
        let refs: Vec<Value> = chosen
            .iter()
            .map(|s| json!({"part": s.part, "seq": s.seq}))
            .collect();
        let text = chosen
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        evidence.push(json!({
            "question": question,
            "refs": refs,
            "text": text,
            "pdf_page": chosen[0].pdf_page,
            "certain": certain,
        }));
    }

    let parts_json: Vec<Value> = parts
        .iter()
        .map(|(part, list)| {
            let sentences: Vec<Value> = list
                .iter()
                .map(|s| {
                    json!({
                        "seq": s.seq,
                        "speaker": s.speaker,
                        "text": s.text,
                        "underlined": s.underlined,
                        "margin_numbers": s.margin_numbers,
                        "pdf_page": s.pdf_page,
                    })
                })
                .collect();
            json!({"part": part, "sentences": sentences})
        })
        .collect();
    (
        json!({
            "parts": parts_json,
            "evidence": evidence,
            "missing_evidence": missing,
            "pages_failed": pages_failed,
        }),
        warnings,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sentence(text: &str, numbers: &[i64], underlined: bool) -> RawSentence {
        RawSentence {
            text: text.to_owned(),
            speaker: None,
            underlined,
            margin_numbers: numbers.to_vec(),
            part_starts: None,
        }
    }

    fn page(pdf_page: u32, sentences: Vec<RawSentence>) -> PageRead {
        PageRead {
            pdf_page,
            sentences: Some(sentences),
        }
    }

    #[test]
    fn f01_r17_the_page_shape_accepts_a_plain_reply() {
        let value = json!({"sentences": [{"text": "Hi.", "speaker": null, "underlined": false,
            "margin_numbers": [], "part_starts": null}]});
        assert!(page_shape().check(&value).is_ok());
        assert!(sentences_of(&value).is_some_and(|list| list.len() == 1));
    }

    #[test]
    fn f01_r17_numbers_are_sorted_once_and_a_blank_sentence_is_dropped() {
        let pages = [page(
            3,
            vec![
                sentence("  a   b \n", &[16, 15, 15], true),
                sentence("   ", &[], false),
            ],
        )];
        let (out, warnings) = join_pages(&pages);
        let sentences = &out["parts"][0]["sentences"];
        assert_eq!(sentences.as_array().map(Vec::len), Some(1));
        assert_eq!(sentences[0]["text"], "a b");
        assert_eq!(sentences[0]["margin_numbers"], json!([15, 16]));
        assert!(
            warnings
                .iter()
                .any(|w| w.code == PART_MISMATCH && w.path == "parts[0].sentences[0]")
        );
    }

    #[test]
    fn f01_r17_a_failed_page_is_named() {
        let pages = [
            page(1, vec![sentence("x", &[], false)]),
            PageRead {
                pdf_page: 2,
                sentences: None,
            },
        ];
        let (out, warnings) = join_pages(&pages);
        assert_eq!(out["pages_failed"], json!([2]));
        assert!(
            warnings
                .iter()
                .any(|w| w.path == "pages[1]" && w.code == NEEDS_CHECK)
        );
    }
}
