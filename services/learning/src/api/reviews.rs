//! Today's review queue and the game rounds (F07-R03, R04, R09, R12). Both show word meanings,
//! so both are closed while the learner has any exam open (F02-R08, F02-R18). Every query
//! carries the caller's `user_id`. Words, sentences and meanings are never logged.

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::body::{parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::errors::store_error;
use super::idempotent::{self, Call};
use super::reply::Reply;
use crate::app::AppState;
use crate::card_audio;
use crate::store::card_audio::{self as audio_store, Ready};
use crate::store::cards::{self, CardRow, ContextRow};
use crate::store::fsrs_params;
use crate::store::queue::{self as store, Reviewed};
use crate::store::reviews::logs_of;
use crate::vocab::collocation::L1Match;
use crate::vocab::games::{self, Exercise, Material, Others};
use crate::vocab::queue::{self, Candidate, Done, PAGE};
use crate::vocab::schedule::{Retention, local_date, next_due};
use crate::vocab::{Game, Memory};

const MAX_MINUTES: u32 = 180;
const DEFAULT_ROUND: usize = 8;
const ROUND_SIZES: std::ops::RangeInclusive<u64> = 4..=20;
fn invalid(field: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, "INVALID")]))
}

async fn words_open(state: &AppState, user_id: Uuid) -> ApiResult<()> {
    if state.lock.any_open(user_id).await {
        return Err(problems::words_locked());
    }
    Ok(())
}

/// The time of the manual or system clock, cut to what the database keeps.
fn now_of(state: &AppState) -> OffsetDateTime {
    let now = state.clock.now();
    let micros = now.nanosecond() / 1000 * 1000;
    now.replace_nanosecond(micros).unwrap_or(now)
}

struct QueueQuery {
    minutes: Option<u32>,
    games: bool,
}

fn queue_query(uri: &Uri) -> ApiResult<QueueQuery> {
    let mut query = QueueQuery {
        minutes: None,
        games: false,
    };
    for (name, value) in query_pairs(uri) {
        match name.as_str() {
            "minutes" => {
                let minutes = value
                    .parse()
                    .ok()
                    .filter(|minutes| (1..=MAX_MINUTES).contains(minutes))
                    .ok_or_else(|| invalid("minutes"))?;
                query.minutes = Some(minutes);
            }
            "games" => query.games = value.parse().map_err(|_| invalid("games"))?,
            _ => {}
        }
    }
    Ok(query)
}

/// The study day of each word's first review, and what was done today.
pub(super) fn done_on(today: Date, history: &[Reviewed]) -> (HashMap<Uuid, Date>, Done) {
    let mut first_days: HashMap<Uuid, Date> = HashMap::new();
    for reviewed in history {
        first_days
            .entry(reviewed.card_id)
            .and_modify(|day| *day = (*day).min(reviewed.first_day))
            .or_insert(reviewed.first_day);
    }
    let done = Done {
        reviews: history
            .iter()
            .filter(|reviewed| reviewed.today)
            .filter(|reviewed| {
                first_days
                    .get(&reviewed.card_id)
                    .is_some_and(|day| *day < today)
            })
            .count(),
        new_words: first_days.values().filter(|day| **day >= today).count(),
    };
    (first_days, done)
}

fn sentences_of(contexts: &HashMap<Uuid, Vec<ContextRow>>, card_id: Uuid) -> Vec<String> {
    contexts
        .get(&card_id)
        .into_iter()
        .flatten()
        .map(|context| context.sentence.clone())
        .collect()
}

fn material<'a>(card: &'a CardRow, sentences: &'a [String], sounds: &Ready) -> Material<'a> {
    Material {
        headword: &card.headword,
        paraphrases: &card.content.paraphrases,
        collocations: &card.content.collocations,
        sentences,
        has_audio: sounds.contains_key(&card.id),
    }
}

fn choices_json(exercise: &Exercise<'_>) -> Vec<Value> {
    exercise
        .choices
        .iter()
        .map(|choice| json!({"text": choice.text, "correct": choice.correct}))
        .collect()
}

fn time_of(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

/// How often this memory was scheduled.
fn reps_of(cards: &[Candidate], card_id: Uuid, memory: Memory) -> usize {
    cards
        .iter()
        .filter(|card| card.card_id == card_id)
        .flat_map(|card| &card.memories)
        .find(|state| state.memory == memory)
        .and_then(|state| usize::try_from(state.reps).ok())
        .unwrap_or(0)
}

/// `GET /api/v1/reviews/queue`.
pub async fn queue(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let query = queue_query(&uri)?;
    let now = now_of(&state);
    let today = local_date(now);

    let mut conn = state.pool.acquire().await?;
    let store::Active {
        cards: mut candidates,
        phrases,
    } = store::active_cards(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let history = store::history(&mut conn, user_id, today)
        .await
        .map_err(store_error)?;
    let (first_days, done) = done_on(today, &history);
    for card in &mut candidates {
        card.first_day = first_days.get(&card.card_id).copied();
    }
    let plan = queue::plan(&candidates, done, query.minutes, now);
    let page = &plan.slots[..plan.slots.len().min(PAGE)];

    let ids: Vec<Uuid> = page.iter().map(|slot| slot.card_id).collect();
    // Every card of today is asked its sound now, so that a later page has it.
    let planned: Vec<Uuid> = plan.slots.iter().map(|slot| slot.card_id).collect();
    audio_store::request(&mut conn, user_id, &planned, now)
        .await
        .map_err(store_error)?;
    let sounds = audio_store::ready(&mut conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let rows = cards::by_ids(&mut conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let contexts = cards::contexts_of(&mut conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let logs = logs_of(&mut conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let ai_fields = store::ai_fields(&mut conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let words = candidates
        .iter()
        .filter(|card| !phrases.contains_key(&card.card_id));
    let play = query.games && words.count() >= games::MIN_CARDS;
    let others = if play {
        store::choice_pool(&mut conn, user_id)
            .await
            .map_err(store_error)?
    } else {
        Others::default()
    };
    let parameters = fsrs_params::active(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    drop(conn);

    let mut items = Vec::with_capacity(page.len());
    for (position, slot) in page.iter().enumerate() {
        // A card deleted since the queue was planned is left out.
        let Some(card) = rows.get(&slot.card_id) else {
            continue;
        };
        let sentences = sentences_of(&contexts, slot.card_id);
        let phrase = phrases.get(&slot.card_id).copied();
        let mut options = vec![(Game::Flashcard, Exercise::default())];
        if play && !slot.is_new && phrase.is_none() {
            let seed = state.ids.next_id();
            let material = material(card, &sentences, &sounds);
            options.extend(games::games_of(slot.memory).iter().filter_map(|game| {
                games::exercise(*game, material, &others, seed).map(|found| (*game, found))
            }));
        }
        // By position, so that a session is mixed.
        let chosen = position % options.len();
        let (game, exercise) = options.swap_remove(chosen);
        let log = logs.get(&(slot.card_id, slot.memory));
        let retention = if phrase == Some(L1Match::Different) {
            Retention::Higher
        } else {
            Retention::Usual
        };
        let log = log.map(Vec::as_slice).unwrap_or_default();
        let [again, hard, good, easy] = next_due(log, game, now, retention, &parameters)
            .map_err(|_| ApiError::from(Problem::internal()))?;
        // A phrase is met in another of its sentences each time.
        let turn = if phrase.is_some() {
            reps_of(&candidates, slot.card_id, slot.memory)
        } else {
            0
        };
        let sentence = exercise.sentence.or_else(|| {
            let index = turn.checked_rem(sentences.len())?;
            sentences.get(index).map(String::as_str)
        });
        let item = json!({
            "card_id": slot.card_id,
            "kind": if phrase.is_some() { "collocation" } else { "word" },
            "memory": slot.memory.as_str(),
            "is_new": slot.is_new,
            "game": game.as_str(),
            "face": {
                "headword": card.headword,
                "pos": card.content.pos,
                "ipa_uk": card.content.ipa_uk,
                "ipa_us": card.content.ipa_us,
                "meaning": {"vi": card.content.meaning_vi, "en": card.content.meaning_en},
                "sentence": sentence,
                "audio_uk_url": null,
                "audio_us_url": null,
                "image_url": null,
                "ai_fields": ai_fields.get(&slot.card_id).cloned().unwrap_or_default(),
            },
            "next_due": {
                "again": time_of(again),
                "hard": time_of(hard),
                "good": time_of(good),
                "easy": time_of(easy),
            },
            "choices": choices_json(&exercise),
            "synonyms": exercise.synonyms,
        });
        items.push((slot.card_id, item));
    }
    let urls = card_audio::links(&state, user_id, &sounds, &ids).await;
    let items: Vec<Value> = items
        .into_iter()
        .map(|(card_id, mut item)| {
            card_audio::put(&mut item["face"], urls.get(&card_id));
            item
        })
        .collect();
    let body = json!({
        "items": items,
        "new_count": plan.new_count,
        "due_count": plan.due_count,
        "spread_days": plan.spread_days,
        "estimated_minutes": plan.estimated_minutes,
    });
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

fn round_size(bytes: &[u8]) -> ApiResult<usize> {
    let map = parse_object(bytes, &["size"])?;
    match map.get("size") {
        None => Ok(DEFAULT_ROUND),
        Some(value) => value
            .as_u64()
            .filter(|size| ROUND_SIZES.contains(size))
            .and_then(|size| usize::try_from(size).ok())
            .ok_or_else(|| invalid("size")),
    }
}

/// `POST /api/v1/games/{kind}/rounds`: one round of a game. It changes no schedule.
pub async fn start_round(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(kind): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let game = Game::parse(&kind)
        .filter(|game| *game != Game::Flashcard)
        .ok_or_else(ApiError::not_found)?;
    let bytes = read_body(body).await?;
    let call = Call {
        scope: user_id,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    idempotent::run(&state, call, || async {
        round(&state, user_id, game, round_size(&bytes)?).await
    })
    .await
}

fn use_enabled(card: &Candidate) -> bool {
    card.memories
        .iter()
        .any(|state| state.memory == Memory::Use)
}

/// Words reviewed before that fit the game: the due ones first, then the longest unreviewed.
async fn round(state: &AppState, user_id: Uuid, game: Game, size: usize) -> ApiResult<Reply> {
    let now = now_of(state);
    let mut conn = state.pool.acquire().await?;
    let store::Active {
        cards: candidates,
        phrases,
    } = store::active_cards(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let history = store::history(&mut conn, user_id, local_date(now))
        .await
        .map_err(store_error)?;
    let reviewed: HashMap<(Uuid, Memory), OffsetDateTime> = history
        .iter()
        .map(|reviewed| ((reviewed.card_id, reviewed.memory), reviewed.last_at))
        .collect();
    let (first_days, _) = done_on(local_date(now), &history);
    let started: Vec<&Candidate> = candidates
        .iter()
        .filter(|card| first_days.contains_key(&card.card_id))
        // Games are played with words only.
        .filter(|card| !phrases.contains_key(&card.card_id))
        .collect();
    let ids: Vec<Uuid> = started.iter().map(|card| card.card_id).collect();
    let rows = cards::by_ids(&mut conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let contexts = cards::contexts_of(&mut conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    let others = store::choice_pool(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    audio_store::request(&mut conn, user_id, &ids, now)
        .await
        .map_err(store_error)?;
    let sounds = audio_store::ready(&mut conn, user_id, &ids)
        .await
        .map_err(store_error)?;
    drop(conn);

    let mut fitting = Vec::new();
    for candidate in started {
        let Some(card) = rows.get(&candidate.card_id) else {
            continue;
        };
        let memory = games::round_memory(game, use_enabled(candidate));
        let sentences = sentences_of(&contexts, card.id);
        let seed = state.ids.next_id();
        let material = material(card, &sentences, &sounds);
        let Some(exercise) = games::exercise(game, material, &others, seed) else {
            continue;
        };
        let due = candidate.memories.iter().any(|state| {
            state.memory == memory && state.due_at.is_some_and(|due_at| due_at <= now)
        });
        let last = reviewed.get(&(card.id, memory)).copied();
        let item = json!({
            "card_id": card.id,
            "memory": memory.as_str(),
            "headword": card.headword,
            "pos": card.content.pos,
            "meaning": {"vi": card.content.meaning_vi, "en": card.content.meaning_en},
            "ipa_uk": card.content.ipa_uk,
            "ipa_us": card.content.ipa_us,
            "sentence": exercise.sentence.or_else(|| sentences.first().map(String::as_str)),
            "audio_uk_url": null,
            "audio_us_url": null,
            "choices": choices_json(&exercise),
            "synonyms": exercise.synonyms,
        });
        fitting.push(((!due, last, card.id), item));
    }
    if fitting.len() < games::MIN_CARDS {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "NOT_ENOUGH_CARDS",
            "Not enough cards",
        )
        .with_detail("The game needs at least 8 cards."));
    }
    fitting.sort_by_key(|(order, _)| *order);
    let chosen: Vec<_> = fitting.into_iter().take(size).collect();
    let shown: Vec<Uuid> = chosen.iter().map(|((_, _, card_id), _)| *card_id).collect();
    let urls = card_audio::links(state, user_id, &sounds, &shown).await;
    let items: Vec<Value> = chosen
        .into_iter()
        .map(|((_, _, card_id), mut item)| {
            card_audio::put(&mut item, urls.get(&card_id));
            item
        })
        .collect();
    Ok(Reply::json(StatusCode::OK, json!({"items": items})))
}
