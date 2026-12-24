//! HTTP layer: routing, input checks, who is calling. Rules live in their own modules, SQL in
//! `store`.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get, patch, post, put};
use axum::{Json, Router};
use common::problem::Problem;
use serde_json::json;

use crate::app::AppState;

pub mod activity;
pub mod audit;
pub mod body;
pub mod caller;
pub mod card_imports;
pub mod cards;
pub mod collocation_sessions;
pub mod collocations;
pub mod daily;
pub mod decks;
pub mod diagnoses;
pub mod dictation;
pub mod dictionary;
pub mod error;
pub mod errors;
pub mod export;
pub mod grammar;
pub mod grammar_placement;
pub mod grammar_reports;
pub mod grammar_sessions;
pub mod grammar_today;
pub mod grammar_topics;
pub mod guided;
pub mod idempotent;
pub mod listening;
pub mod notifications;
pub mod patterns;
pub mod progress;
pub mod reply;
pub mod reviews;
pub mod streak;
pub mod study_plan;
pub mod suggestions;
pub mod sync;
pub mod sync_cards;
pub mod sync_changes;
pub mod sync_grammar;
pub mod sync_pack;
pub mod transcript;
pub mod translations;

type Routes = Vec<(&'static str, MethodRouter<Arc<AppState>>)>;

/// The paths of the contract that this service does not serve yet, each with the task that
/// will. A test checks that every path of the contract is served or listed here, so a call
/// cannot be forgotten and a served route cannot be left out of the contract.
pub const NOT_YET_SERVED: [(&str, &str); 1] = [("/health", "common")];

/// The one list of routes.
fn routes() -> Routes {
    vec![
        (
            "/api/v1/listening/sections/{section_id}/transcript",
            get(transcript::get_section_transcript),
        ),
        (
            "/api/v1/listening/sections/{section_id}/translations",
            post(translations::translate_sentences),
        ),
        (
            "/api/v1/listening/dictations",
            post(dictation::save_dictation),
        ),
        ("/api/v1/activity", post(activity::record_activity)),
        ("/api/v1/admin/audit/learning", get(audit::list)),
        ("/api/v1/streak", get(streak::get)),
        (
            "/api/v1/notifications/{notification_id}/snooze",
            post(notifications::snooze),
        ),
        ("/api/v1/dictionary/lookup", get(dictionary::lookup)),
        ("/api/v1/cards", get(cards::list).post(cards::create)),
        ("/api/v1/cards/imports", post(card_imports::preview)),
        (
            "/api/v1/cards/imports/{import_id}/commit",
            post(card_imports::commit),
        ),
        (
            "/api/v1/cards/{card_id}",
            get(cards::get).patch(cards::update).delete(cards::delete),
        ),
        ("/api/v1/cards/{card_id}/restore", post(cards::restore)),
        ("/api/v1/cards/{card_id}/contexts", post(cards::add_context)),
        ("/api/v1/cards/{card_id}/state", post(cards::set_state)),
        (
            "/api/v1/cards/{card_id}/verify-cambridge",
            post(cards::verify),
        ),
        ("/api/v1/cards/{card_id}/autofill", post(cards::autofill)),
        ("/api/v1/cards/{card_id}/clips", get(cards::clips)),
        ("/api/v1/reviews/queue", get(reviews::queue)),
        ("/api/v1/sync/reviews", post(sync::sync_reviews)),
        (
            "/api/v1/sync/changes",
            get(sync_changes::changes).post(sync_changes::push),
        ),
        ("/api/v1/sync/pack", get(sync_pack::get)),
        ("/api/v1/games/{kind}/rounds", post(reviews::start_round)),
        ("/api/v1/decks", get(decks::list).post(decks::create)),
        (
            "/api/v1/decks/{deck_id}",
            get(decks::get).patch(decks::update).delete(decks::delete),
        ),
        ("/api/v1/decks/{deck_id}/add", post(decks::add)),
        (
            "/api/v1/collocations",
            get(collocations::list).post(collocations::create),
        ),
        ("/api/v1/collocations/suggestions", get(suggestions::list)),
        (
            "/api/v1/collocations/sessions",
            post(collocation_sessions::start),
        ),
        (
            "/api/v1/collocations/sessions/{session_id}/answers",
            post(collocation_sessions::answer),
        ),
        (
            "/api/v1/collocations/{collocation_id}",
            get(collocations::get)
                .patch(collocations::update)
                .delete(collocations::delete),
        ),
        (
            "/api/v1/collocations/{collocation_id}/restore",
            post(collocations::restore),
        ),
        ("/api/v1/progress/collocations", get(collocations::progress)),
        ("/api/v1/progress/vocab", get(progress::vocab)),
        ("/api/v1/progress/overview", get(progress::overview)),
        ("/api/v1/progress/skills/{skill}", get(progress::skill)),
        ("/api/v1/progress/grammar", get(progress::grammar_mastery)),
        ("/api/v1/progress/export", get(export::progress)),
        ("/api/v1/errors/export", get(export::errors)),
        (
            "/api/v1/errors/{error_id}/dispute",
            post(errors::dispute).delete(errors::withdraw_dispute),
        ),
        ("/api/v1/errors/stats", get(errors::stats)),
        ("/api/v1/listening/level", get(listening::get_level)),
        ("/api/v1/listening/placement", post(listening::place_level)),
        ("/api/v1/listening/suggested", get(listening::get_suggested)),
        (
            "/api/v1/attempts/{attempt_id}/diagnoses",
            get(diagnoses::list_queue),
        ),
        (
            "/api/v1/attempts/{attempt_id}/diagnoses/{question_id}",
            get(diagnoses::get_prompt).post(diagnoses::save_diagnosis),
        ),
        (
            "/api/v1/attempts/{attempt_id}/diagnoses/{question_id}/suggestion",
            post(diagnoses::suggest_cause),
        ),
        ("/api/v1/error-patterns", get(patterns::list)),
        ("/api/v1/error-patterns/{pattern_id}", get(patterns::detail)),
        (
            "/api/v1/error-patterns/{pattern_id}/status",
            post(patterns::set_status),
        ),
        ("/api/v1/errors/{error_id}", patch(patterns::update_error)),
        (
            "/api/v1/grammar/topics/{topic_code}/lesson",
            get(grammar::get_lesson),
        ),
        ("/api/v1/daily-session", get(daily::get).patch(daily::patch)),
        (
            "/api/v1/daily-session/items/{item_id}/progress",
            post(daily::progress),
        ),
        ("/api/v1/daily-session/rebuild", post(daily::rebuild)),
        ("/api/v1/guided-sessions", post(guided::start)),
        (
            "/api/v1/guided-sessions/{session_id}",
            get(guided::get).patch(guided::patch),
        ),
        (
            "/api/v1/study-plan",
            get(study_plan::get).put(study_plan::put),
        ),
        ("/api/v1/grammar/today", get(grammar_today::get)),
        ("/api/v1/grammar/topics", get(grammar_topics::list)),
        ("/api/v1/grammar/order", put(grammar_topics::put_order)),
        ("/api/v1/grammar/search", get(grammar_topics::search)),
        (
            "/api/v1/grammar/placement",
            get(grammar_placement::get).post(grammar_placement::post),
        ),
        (
            "/api/v1/grammar/exercises/{exercise_id}/report",
            post(grammar_reports::report),
        ),
        ("/api/v1/grammar/sessions", post(grammar_sessions::start)),
        (
            "/api/v1/grammar/sessions/{session_id}",
            get(grammar_sessions::get).patch(grammar_sessions::patch),
        ),
        (
            "/api/v1/grammar/sessions/{session_id}/answers",
            post(grammar_sessions::answer),
        ),
        (
            "/api/v1/grammar/answers/{answer_id}/dispute",
            post(grammar_sessions::dispute).delete(grammar_sessions::withdraw),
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

/// `GET /ready`: the database answers. Monitoring only, not in the contract.
async fn ready(State(state): State<Arc<AppState>>) -> Response {
    if let Err(error) = sqlx::query("SELECT 1").execute(&state.pool).await {
        tracing::warn!(error = %error, "database is not reachable");
        return Problem::unavailable().into_response();
    }
    Json(json!({"status": "ready"})).into_response()
}
