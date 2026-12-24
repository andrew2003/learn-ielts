//! `GET /api/v1/progress/export` and `GET /api/v1/errors/export` (F12-R02, F09-R04): the last
//! twelve months as a CSV or PDF file. Dates, scores, codes and counts only: no answer, essay,
//! word or note of the learner, so they stay open during an exam.

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, Uri, header};
use axum::response::Response;
use common::problem::Problem;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::body::{field_error, query_pairs};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use crate::app::AppState;
use crate::export::{self, Sheet, Table, name, word};
use crate::identity::profile::{self, LearnerProfile};
use crate::progress::{band, view};
use crate::store::attempt_progress::{self, Row};
use crate::store::{error_instances, study_days, zone};

const MAX_ROWS: usize = 10_000;
/// The reason of a valid exam that the estimate no longer uses.
const NOT_NEWEST: &str = "not_newest";

#[derive(Clone, Copy)]
enum Format {
    Csv,
    Pdf,
}

impl Format {
    fn of(uri: &Uri) -> ApiResult<Self> {
        let mut format = None;
        for (name, value) in query_pairs(uri) {
            if name == "format" {
                format = Some(value);
            }
        }
        match format.as_deref() {
            Some("csv") => Ok(Self::Csv),
            Some("pdf") => Ok(Self::Pdf),
            Some(_) => Err(field_error("format", "INVALID")),
            None => Err(field_error("format", "REQUIRED")),
        }
    }
}

/// Who asked, and the days the file covers: after `after`, up to `today`.
struct Period {
    profile: LearnerProfile,
    now: OffsetDateTime,
    after: Date,
    today: Date,
}

async fn period(state: &AppState, user_id: Uuid) -> ApiResult<Period> {
    let now = state.clock.now();
    let profile = profile::for_user(state, user_id, now).await;
    let mut conn = state.pool.acquire().await?;
    let today = zone::local_date(&mut conn, now, &profile.tz)
        .await
        .map_err(store_error)?;
    // 29 February has no day a year before it.
    let after = today
        .replace_year(today.year() - 1)
        .unwrap_or_else(|_| today.saturating_sub(Duration::days(366)));
    Ok(Period {
        profile,
        now,
        after,
        today,
    })
}

/// `GET /api/v1/progress/export`
pub async fn progress(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let format = Format::of(&uri)?;
    let period = period(&state, caller.user_id).await?;
    let locale = period.profile.locale.as_str();
    let mut conn = state.pool.acquire().await?;
    let studied = study_days::between(
        &mut conn,
        caller.user_id,
        period.after.saturating_add(Duration::days(1)),
        period.today,
    )
    .await
    .map_err(store_error)?;
    let rows =
        attempt_progress::of_skill(&mut conn, caller.user_id, "listening", &period.profile.tz)
            .await?;
    drop(conn);
    let days = Table {
        header: header_of(locale, &["date", "minutes"]),
        rows: studied
            .iter()
            .filter(|day| day.seconds > 0)
            .map(|day| vec![day.day.to_string(), (day.seconds / 60).to_string()])
            .collect(),
    };
    let sheet = Sheet {
        title: word(locale, "progress_title"),
        tables: vec![days, attempts_table(locale, &rows, &period)],
    };
    download(sheet, format, "progress", period.today).await
}

fn header_of(locale: &str, keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| word(locale, key)).collect()
}

/// The attempts of the period, oldest first. Whether an exam counts depends on all of them.
fn attempts_table(locale: &str, rows: &[Row], period: &Period) -> Table {
    let points: HashMap<Uuid, band::Point> = band::points(&view::attempts_of(rows), period.now)
        .into_iter()
        .map(|point| (point.attempt_id, point))
        .collect();
    let recent: Vec<(&Row, Date)> = rows
        .iter()
        .filter_map(|row| Some((row, row.local_day.filter(|day| *day > period.after)?)))
        .collect();
    let listed = recent
        .iter()
        .skip(recent.len().saturating_sub(MAX_ROWS))
        .map(|(row, day)| {
            let point = points.get(&row.attempt_id);
            let counted = point.is_some_and(|point| point.counted);
            let reason = point.filter(|point| !point.counted).map(|point| {
                if point.ai_made {
                    "ai_made"
                } else {
                    point.excluded.map_or(NOT_NEWEST, band::Excluded::as_str)
                }
            });
            let band = match (row.band, row.band_note.as_deref()) {
                (Some(band), _) => format!("{band:.1}"),
                (None, Some("BELOW_4")) => "<4.0".to_owned(),
                (None, _) => String::new(),
            };
            vec![
                day.to_string(),
                name(locale, "mode", &row.mode),
                row.raw.to_string(),
                row.max.to_string(),
                band,
                word(locale, if counted { "yes" } else { "no" }),
                reason.map_or_else(String::new, |reason| name(locale, "excluded", reason)),
            ]
        })
        .collect();
    Table {
        header: header_of(
            locale,
            &[
                "date", "mode", "correct", "total", "band", "counted", "excluded",
            ],
        ),
        rows: listed,
    }
}

/// `GET /api/v1/errors/export`
pub async fn errors(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let format = Format::of(&uri)?;
    let period = period(&state, caller.user_id).await?;
    let locale = period.profile.locale.as_str();
    let mut conn = state.pool.acquire().await?;
    let limit = i64::try_from(MAX_ROWS).unwrap_or(i64::MAX);
    let found = error_instances::daily_counts(
        &mut conn,
        caller.user_id,
        &period.profile.tz,
        period.after,
        limit,
    )
    .await
    .map_err(store_error)?;
    drop(conn);
    let table = Table {
        header: header_of(locale, &["date", "skill", "code", "cause", "count"]),
        // The newest rows are kept when there are too many; they are printed oldest first.
        rows: found
            .into_iter()
            .rev()
            .map(|row| {
                vec![
                    row.day.to_string(),
                    name(locale, "skill", &row.skill),
                    name(locale, "code", &row.code),
                    name(locale, "cause", &row.cause),
                    row.count.to_string(),
                ]
            })
            .collect(),
    };
    let sheet = Sheet {
        title: word(locale, "errors_title"),
        tables: vec![table],
    };
    download(sheet, format, "errors", period.today).await
}

async fn download(sheet: Sheet, format: Format, name: &str, today: Date) -> ApiResult<Response> {
    let (content_type, extension, file) = match format {
        Format::Csv => ("text/csv; charset=utf-8", "csv", export::csv(&sheet)),
        Format::Pdf => (
            "application/pdf",
            "pdf",
            // Shaping thousands of lines would hold up the other requests of this thread.
            tokio::task::spawn_blocking(move || export::pdf::render(&sheet))
                .await
                .unwrap_or_default(),
        ),
    };
    let Some(file) = file else {
        tracing::error!(format = extension, "cannot build the export file");
        return Err(ApiError::from(Problem::internal()));
    };
    let mut response = Response::new(Body::from(file));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    let disposition = format!("attachment; filename=\"{name}-{today}.{extension}\"");
    if let Ok(value) = HeaderValue::from_str(&disposition) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}
