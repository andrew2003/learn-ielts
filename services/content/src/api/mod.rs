//! HTTP layer: routing, input checks, who is calling. Rules live in `domain`, SQL in `store`.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get, post};
use axum::{Json, Router};
use common::problem::Problem;
use serde_json::json;

use crate::app::AppState;

pub mod ai_sections;
pub mod answers;
pub mod body;
pub mod caller;
pub mod complete;
pub mod error;
pub mod idempotent;
pub mod imports;
pub mod library;
pub mod listening_parts;
pub mod material;
pub mod media;
pub mod overrides;
pub mod paging;
pub mod reports;
pub mod review_queue;
pub mod sections;
pub mod snapshots;
pub mod transcript;
pub mod transcript_edit;
pub mod uploads;
pub mod version_material;
pub mod views;
pub mod word_clips;

type Routes = Vec<(&'static str, MethodRouter<Arc<AppState>>)>;

/// The one list of routes. A test compares its paths with the contract, so a route that is not
/// in the contract cannot appear unnoticed.
fn routes() -> Routes {
    vec![
        ("/api/v1/uploads", post(uploads::create_upload)),
        (
            "/api/v1/uploads/{upload_id}",
            get(uploads::get_upload).delete(uploads::cancel_upload),
        ),
        (
            "/api/v1/uploads/{upload_id}/complete",
            post(uploads::complete_upload),
        ),
        (
            "/api/v1/imports",
            post(imports::create_import).get(imports::list_imports),
        ),
        (
            "/api/v1/imports/{import_id}",
            get(imports::get_import).delete(imports::trash_import),
        ),
        (
            "/api/v1/imports/{import_id}/detected-tests",
            get(imports::list_detected_tests),
        ),
        (
            "/api/v1/imports/{import_id}/select-tests",
            post(imports::select_tests),
        ),
        (
            "/api/v1/imports/{import_id}/audio-map",
            get(imports::get_audio_map).put(imports::set_audio_map),
        ),
        (
            "/api/v1/imports/{import_id}/retry",
            post(imports::retry_import),
        ),
        (
            "/api/v1/imports/{import_id}/files/{slot}",
            axum::routing::put(imports::put_import_file),
        ),
        (
            "/api/v1/imports/{import_id}/originals",
            axum::routing::patch(imports::move_originals),
        ),
        (
            "/api/v1/imports/{import_id}/sections/{skill}",
            get(sections::get_section).patch(sections::edit_section),
        ),
        (
            "/api/v1/imports/{import_id}/sections/{skill}/undo",
            post(sections::undo_section),
        ),
        (
            "/api/v1/imports/{import_id}/complete",
            post(complete::complete_import),
        ),
        ("/api/v1/test-sets", get(library::list_test_sets)),
        (
            "/api/v1/test-sets/{test_set_id}",
            get(library::get_test_set),
        ),
        ("/api/v1/tests", get(library::list_tests)),
        (
            "/api/v1/tests/{test_id}",
            get(library::get_test)
                .patch(library::update_test)
                .delete(library::delete_test),
        ),
        ("/api/v1/trash/tests", get(library::list_trashed_tests)),
        (
            "/api/v1/trash/tests/{test_id}/restore",
            post(library::restore_test),
        ),
        ("/api/v1/media/links", post(media::create_media_links)),
        (
            "/api/v1/content-reports",
            post(reports::create_content_report),
        ),
        ("/api/v1/admin/audit/content", get(review_queue::list_audit)),
        (
            "/api/v1/admin/content/queue",
            get(review_queue::list_review_queue),
        ),
        (
            "/api/v1/admin/content/queue/{item_id}",
            get(review_queue::get_review_item),
        ),
        (
            "/api/v1/admin/content/queue/{item_id}/claim",
            post(review_queue::claim_review_item),
        ),
        (
            "/api/v1/admin/content/queue/{item_id}/decision",
            post(review_queue::decide_review_item),
        ),
        (
            "/api/v1/admin/content/tests/{test_id}/takedown",
            post(review_queue::take_down_test),
        ),
        (
            "/api/v1/admin/content/tests/{test_id}/restore",
            post(review_queue::reinstate_test),
        ),
        (
            "/api/v1/questions/{question_id}/answer-override",
            axum::routing::put(overrides::put_answer_override)
                .delete(overrides::delete_answer_override),
        ),
        (
            "/api/v1/questions/{question_id}/answer-history",
            get(overrides::get_answer_history),
        ),
        (
            "/api/v1/sections/{section_id}/transcript",
            get(transcript_edit::get_section_transcript)
                .patch(transcript_edit::edit_section_transcript),
        ),
        (
            "/internal/v1/imports/{import_id}/material",
            get(material::get_material),
        ),
        ("/internal/v1/snapshots", post(snapshots::create_snapshot)),
        (
            "/internal/v1/versions/{version_id}/material",
            get(version_material::get_version_material),
        ),
        (
            "/internal/v1/ai-sections",
            post(ai_sections::create_ai_section),
        ),
        (
            "/internal/v1/sections/candidates",
            get(ai_sections::get_section_candidates),
        ),
        (
            "/internal/v1/versions/{version_id}/answers",
            get(answers::get_version_answers),
        ),
        (
            "/internal/v1/sections/{section_id}/transcript",
            get(transcript::get_section_transcript),
        ),
        (
            "/internal/v1/listening/parts",
            get(listening_parts::get_listening_parts),
        ),
        (
            "/internal/v1/sections/{section_id}/keyword-source",
            get(listening_parts::get_keyword_source),
        ),
        (
            "/internal/v1/transcripts/search",
            get(word_clips::search_transcript_clips),
        ),
        ("/ready", get(ready)),
    ]
}

/// Paths served besides `/health`.
pub fn route_paths() -> Vec<&'static str> {
    routes().into_iter().map(|(path, _)| path).collect()
}

pub fn router(state: Arc<AppState>) -> Router {
    let mut router = Router::new();
    for (path, handler) in routes() {
        router = router.route(path, handler);
    }
    router
        .fallback(not_found)
        .with_state(state)
        .merge(common::health::router())
        .layer(middleware::from_fn(no_store))
        .layer(middleware::from_fn(common::trace::middleware))
}

async fn not_found() -> Response {
    Problem::not_found().into_response()
}

/// Answers of this service hold personal data: no cache may keep them.
async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

/// `GET /ready`: the database and the file store answer. Monitoring only, not in the contract.
async fn ready(State(state): State<Arc<AppState>>) -> Response {
    if let Err(error) = sqlx::query("SELECT 1").execute(&state.pool).await {
        tracing::warn!(error = %error, "database is not reachable");
        return Problem::unavailable().into_response();
    }
    if let Err(error) = state.objects.ping().await {
        tracing::warn!(error = %error, "file store is not reachable");
        return Problem::unavailable().into_response();
    }
    Json(json!({"status": "ready"})).into_response()
}
