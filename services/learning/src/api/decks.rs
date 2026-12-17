//! Word lists (F07-R01, R14). A learner's list is theirs alone: someone else's is a `404`. Only
//! reading a list shows meanings, so only that is closed during an exam. Titles, words and
//! meanings are never logged.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::problem::Problem;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::body::{parse_id, parse_object, query_pairs, read_body};
use super::caller::UserCaller;
use super::cards::{invalid, refused, words_open, write};
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::reply::Reply;
use crate::app::AppState;
use crate::dictionary::lookup::Merged;
use crate::store::cards::{self as card_store, Inserted, NewCard};
use crate::store::decks::{self as store, DeckRow, ItemRow};
use crate::vocab::card::{self, Content, Draft, Field, FieldValue, Origin, Source};
use crate::wordbook;

const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 100;
const MAX_TITLE_CHARS: usize = 100;
const MAX_OWN_DECKS: i64 = 200;
const MAX_ITEMS: i64 = 2000;
/// Ids in one change of a list.
const MAX_IDS: usize = 1000;
const VISIBILITIES: [&str; 2] = ["private", "contribute"];

fn summary_json(deck: &DeckRow) -> Value {
    json!({
        "id": deck.id,
        "title": deck.title,
        "kind": if deck.system { "system" } else { "user" },
        "visibility": deck.visibility,
        "word_count": deck.word_count,
        "in_my_cards_count": deck.in_my_cards_count,
    })
}

fn item_json(item: &ItemRow) -> Value {
    json!({
        "item_id": item.id,
        "headword": item.headword,
        "pos": item.pos,
        "meaning": {"vi": item.meaning_vi, "en": item.meaning_en},
        "card_id": item.card_id,
    })
}

fn bad_cursor() -> ApiError {
    ApiError::from(Problem::bad_request("The cursor is not valid."))
}

fn decode<T: serde::de::DeserializeOwned>(cursor: &str) -> ApiResult<T> {
    URL_SAFE_NO_PAD
        .decode(cursor)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or_else(bad_cursor)
}

fn encode(value: &Value) -> String {
    URL_SAFE_NO_PAD.encode(value.to_string())
}

/// `limit` and `cursor` of a page.
fn page_query(uri: &Uri) -> ApiResult<(usize, Option<String>)> {
    let mut limit = DEFAULT_LIMIT;
    let mut cursor = None;
    for (name, value) in query_pairs(uri) {
        match name.as_str() {
            "limit" => {
                limit = value
                    .parse()
                    .ok()
                    .filter(|limit| (1..=MAX_LIMIT).contains(limit))
                    .ok_or_else(|| invalid("limit"))?;
            }
            "cursor" => cursor = Some(value),
            _ => {}
        }
    }
    Ok((limit, cursor))
}

/// One more row than asked tells whether there is a next page.
fn more(limit: usize) -> i64 {
    i64::try_from(limit + 1).unwrap_or(i64::MAX)
}

/// `GET /api/v1/decks`.
pub async fn list(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    uri: Uri,
) -> ApiResult<Response> {
    let (limit, cursor) = page_query(&uri)?;
    let after: Option<(bool, String, Uuid)> = cursor.as_deref().map(decode).transpose()?;
    if after
        .as_ref()
        .is_some_and(|(_, title, _)| title.contains('\0'))
    {
        return Err(bad_cursor());
    }
    let after = after
        .as_ref()
        .map(|(system, title, id)| (*system, title.as_str(), *id));
    let mut conn = state.pool.acquire().await?;
    let mut decks = store::list(&mut conn, caller.user_id, after, more(limit))
        .await
        .map_err(store_error)?;
    let has_more = decks.len() > limit;
    decks.truncate(limit);
    let next_cursor = decks
        .last()
        .filter(|_| has_more)
        .map(|deck| encode(&json!([deck.system, deck.title, deck.id])));
    let items: Vec<Value> = decks.iter().map(summary_json).collect();
    let body = json!({"items": items, "next_cursor": next_cursor, "has_more": has_more});
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

fn title_of(map: &Map<String, Value>) -> ApiResult<Option<String>> {
    let Some(value) = map.get("title") else {
        return Ok(None);
    };
    value
        .as_str()
        .and_then(|text| card::clean(text, false))
        .filter(|title| (1..=MAX_TITLE_CHARS).contains(&title.chars().count()))
        .map(Some)
        .ok_or_else(|| invalid("title"))
}

fn visibility_of(map: &Map<String, Value>) -> ApiResult<Option<&str>> {
    let Some(value) = map.get("visibility") else {
        return Ok(None);
    };
    value
        .as_str()
        .filter(|visibility| VISIBILITIES.contains(visibility))
        .map(Some)
        .ok_or_else(|| invalid("visibility"))
}

fn ids_of(map: &Map<String, Value>, field: &str) -> ApiResult<Option<Vec<Uuid>>> {
    let Some(value) = map.get(field) else {
        return Ok(None);
    };
    let list = value.as_array().ok_or_else(|| invalid(field))?;
    if list.len() > MAX_IDS {
        return Err(refused(field, "TOO_MANY"));
    }
    let mut seen = HashSet::new();
    let mut ids = Vec::with_capacity(list.len());
    for value in list {
        let id = value
            .as_str()
            .and_then(|text| Uuid::parse_str(text).ok())
            .ok_or_else(|| invalid(field))?;
        if seen.insert(id) {
            ids.push(id);
        }
    }
    Ok(Some(ids))
}

async fn read_deck(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    deck_id: Uuid,
) -> ApiResult<DeckRow> {
    store::find(tx, user_id, deck_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)
}

/// The learner's own list, locked until the transaction ends.
async fn lock_own(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    deck_id: Uuid,
) -> ApiResult<()> {
    let own = card_store::lock_deck(tx, user_id, deck_id)
        .await
        .map_err(store_error)?;
    if own {
        return Ok(());
    }
    // A system list is seen by everybody, so saying that it is one gives nothing away.
    read_deck(tx, user_id, deck_id).await?;
    Err(
        ApiError::new(StatusCode::CONFLICT, "SYSTEM_DECK", "System deck")
            .with_detail("A system deck cannot be changed or deleted."),
    )
}

async fn create_deck(state: &AppState, user_id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let map = parse_object(bytes, &["title", "visibility"])?;
    let title = title_of(&map)?.ok_or_else(|| refused("title", "REQUIRED"))?;
    let visibility = visibility_of(&map)?.unwrap_or("private");
    let mut tx = state.pool.begin().await?;
    let owned = store::lock_owner(&mut tx, user_id)
        .await
        .map_err(store_error)?;
    if owned >= MAX_OWN_DECKS {
        return Err(refused("title", "DECK_LIMIT"));
    }
    let deck_id = state.ids.next_id();
    let now = state.clock.now();
    store::insert(&mut tx, user_id, deck_id, &title, visibility, now)
        .await
        .map_err(store_error)?;
    let deck = read_deck(&mut tx, user_id, deck_id).await?;
    tx.commit().await?;
    Ok(Reply::json(StatusCode::CREATED, summary_json(&deck)))
}

/// `POST /api/v1/decks`.
pub async fn create(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let bytes = read_body(body).await?;
    let action = || create_deck(&state, user_id, &bytes);
    write(
        &state,
        user_id,
        "POST",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

/// `GET /api/v1/decks/{deck_id}`: the list and a page of its words.
pub async fn get(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(deck_id): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let deck_id = parse_id(&deck_id)?;
    let (limit, cursor) = page_query(&uri)?;
    let after: Option<(i32, Uuid)> = cursor.as_deref().map(decode).transpose()?;
    let mut conn = state.pool.acquire().await?;
    let deck = store::find(&mut conn, user_id, deck_id)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    let mut items = store::items_page(&mut conn, user_id, deck_id, after, more(limit))
        .await
        .map_err(store_error)?;
    let has_more = items.len() > limit;
    items.truncate(limit);
    let next_cursor = items
        .last()
        .filter(|_| has_more)
        .map(|item| encode(&json!([item.position, item.id])));
    let body = json!({
        "deck": summary_json(&deck),
        "items": items.iter().map(item_json).collect::<Vec<_>>(),
        "next_cursor": next_cursor,
        "has_more": has_more,
    });
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

const UPDATE_FIELDS: [&str; 4] = ["title", "visibility", "add_card_ids", "remove_item_ids"];

async fn update_deck(
    state: &AppState,
    user_id: Uuid,
    deck_id: Uuid,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let map = parse_object(bytes, &UPDATE_FIELDS)?;
    if map.is_empty() {
        return Err(refused("body", "REQUIRED"));
    }
    let title = title_of(&map)?;
    let visibility = visibility_of(&map)?;
    let add = ids_of(&map, "add_card_ids")?.unwrap_or_default();
    let remove = ids_of(&map, "remove_item_ids")?.unwrap_or_default();

    let mut tx = state.pool.begin().await?;
    lock_own(&mut tx, user_id, deck_id).await?;
    let now = state.clock.now();
    store::update(&mut tx, user_id, deck_id, title.as_deref(), visibility, now)
        .await
        .map_err(store_error)?;
    if !remove.is_empty() {
        store::remove_items(&mut tx, user_id, deck_id, &remove)
            .await
            .map_err(store_error)?;
    }
    if !add.is_empty() {
        let owned = store::owned_words(&mut tx, user_id, &add)
            .await
            .map_err(store_error)?;
        if usize::try_from(owned).ok() != Some(add.len()) {
            return Err(refused("add_card_ids", "UNKNOWN_CARD"));
        }
        let before = store::item_count(&mut tx, deck_id)
            .await
            .map_err(store_error)?;
        let cards: Vec<(Uuid, Uuid)> = add.iter().map(|id| (*id, state.ids.next_id())).collect();
        store::add_cards(&mut tx, user_id, deck_id, &cards)
            .await
            .map_err(store_error)?;
        let after = store::item_count(&mut tx, deck_id)
            .await
            .map_err(store_error)?;
        if after > before && after > MAX_ITEMS {
            return Err(refused("add_card_ids", "DECK_FULL"));
        }
    }
    let deck = read_deck(&mut tx, user_id, deck_id).await?;
    tx.commit().await?;
    Ok(Reply::json(StatusCode::OK, summary_json(&deck)))
}

/// `PATCH /api/v1/decks/{deck_id}`.
pub async fn update(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(deck_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let deck_id = parse_id(&deck_id)?;
    let bytes = read_body(body).await?;
    let action = || update_deck(&state, user_id, deck_id, &bytes);
    write(
        &state,
        user_id,
        "PATCH",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

/// `DELETE /api/v1/decks/{deck_id}`: the cards stay.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(deck_id): Path<String>,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let deck_id = parse_id(&deck_id)?;
    let body = Bytes::new();
    let action = || async {
        let mut tx = state.pool.begin().await?;
        lock_own(&mut tx, user_id, deck_id).await?;
        store::soft_delete(&mut tx, user_id, deck_id, state.clock.now())
            .await
            .map_err(store_error)?;
        tx.commit().await?;
        Ok(Reply::empty(StatusCode::NO_CONTENT))
    };
    write(
        &state,
        user_id,
        "DELETE",
        uri.path(),
        &headers,
        &body,
        action,
    )
    .await
}

/// What a new card of a list item starts with. A system word takes what the dictionary has for
/// its sense; a word of the learner's own list takes what the item holds.
fn prepared(
    item: &ItemRow,
    system: bool,
    entries: &HashMap<String, Vec<Merged>>,
) -> (Content, BTreeMap<Field, Source>) {
    if system {
        let draft = Draft {
            sense_id: item.sense_id,
            pos: item.pos.clone(),
            ..Draft::default()
        };
        let found: Vec<_> = entries
            .get(&item.headword_key)
            .into_iter()
            .flatten()
            .map(|merged| &merged.entry)
            .collect();
        // A dictionary imported again may no longer have the sense of the list.
        if item.sense_id.is_some()
            && let Ok(prepared) = card::prepare(&draft, &found)
        {
            return (prepared.content, prepared.sources);
        }
    }
    let source = if system {
        Source::Original
    } else {
        Source::User
    };
    let mut content = Content::default();
    let mut sources = BTreeMap::new();
    for (field, value) in [
        (Field::Pos, &item.pos),
        (Field::MeaningVi, &item.meaning_vi),
        (Field::MeaningEn, &item.meaning_en),
    ] {
        if value.is_some() {
            content.set(field, FieldValue::Text(value.clone()));
            sources.insert(field, source);
        }
    }
    (content, sources)
}

/// Makes the cards of the items the caller has no card for; the number made.
async fn make_cards(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    system: bool,
    items: &mut [ItemRow],
) -> ApiResult<usize> {
    let missing: Vec<usize> = (0..items.len())
        .filter(|index| items[*index].card_id.is_none())
        .collect();
    let entries = if system {
        let keys: Vec<String> = missing
            .iter()
            .map(|index| items[*index].headword_key.clone())
            .collect();
        wordbook::find(tx, &keys).await.map_err(store_error)?
    } else {
        HashMap::new()
    };
    // Ids in the order of the list, so that the words are learned in it.
    let mut ids: Vec<Uuid> = missing.iter().map(|_| state.ids.next_id()).collect();
    ids.sort_unstable();
    let mut wanted: Vec<(usize, Uuid)> = missing.into_iter().zip(ids).collect();
    // Written in one order whatever the list, so that two calls cannot block each other.
    wanted.sort_by(|(a, _), (b, _)| {
        (&items[*a].headword_key, &items[*a].meaning_key)
            .cmp(&(&items[*b].headword_key, &items[*b].meaning_key))
    });
    let now = state.clock.now();
    let mut added = 0;
    for (index, card_id) in wanted {
        let item = &items[index];
        let (content, sources) = prepared(item, system, &entries);
        let new = NewCard {
            id: card_id,
            user_id,
            headword: item.headword.clone(),
            sense_id: item.sense_id,
            pos: content.pos,
            ipa_uk: content.ipa_uk,
            ipa_us: content.ipa_us,
            meaning_vi: content.meaning_vi,
            meaning_en: content.meaning_en,
            word_family: content.word_family,
            topic: content.topic,
            cefr: content.cefr,
            note: content.note,
            needs_check: false,
            use_memory: false,
            origin: Origin::Deck,
        };
        let inserted = card_store::insert_with_key(tx, &new, &item.meaning_key, now)
            .await
            .map_err(store_error)?;
        items[index].card_id = Some(match inserted {
            Inserted::Created(card_id) => {
                for (field, source) in sources {
                    let row = card_store::FieldRow {
                        source,
                        revision: 0,
                        previous: None,
                    };
                    card_store::put_field(tx, user_id, card_id, field, &row)
                        .await
                        .map_err(store_error)?;
                }
                added += 1;
                card_id
            }
            Inserted::Exists(card_id) => card_id,
        });
    }
    Ok(added)
}

async fn add_to_cards(
    state: &AppState,
    user_id: Uuid,
    deck_id: Uuid,
    bytes: &[u8],
) -> ApiResult<Reply> {
    let map = parse_object(bytes, &["item_ids"])?;
    let only = ids_of(&map, "item_ids")?;
    if only.as_ref().is_some_and(Vec::is_empty) {
        return Err(refused("item_ids", "REQUIRED"));
    }
    let mut tx = state.pool.begin().await?;
    // The learner's own list is kept from changing; a system list is only read.
    card_store::lock_deck(&mut tx, user_id, deck_id)
        .await
        .map_err(store_error)?;
    let deck = read_deck(&mut tx, user_id, deck_id).await?;
    let mut items = store::items(&mut tx, user_id, deck_id, only.as_deref())
        .await
        .map_err(store_error)?;
    if only.is_some_and(|only| only.len() != items.len()) {
        return Err(refused("item_ids", "UNKNOWN_ITEM"));
    }
    let added = make_cards(state, &mut tx, user_id, deck.system, &mut items).await?;
    if !deck.system {
        let links: Vec<(Uuid, Uuid)> = items
            .iter()
            .filter_map(|item| Some((item.id, item.card_id?)))
            .collect();
        store::set_item_cards(&mut tx, user_id, deck_id, &links)
            .await
            .map_err(store_error)?;
    }
    tx.commit().await?;
    Ok(Reply::json(
        StatusCode::OK,
        json!({"added": added, "already_had": items.len() - added}),
    ))
}

/// `POST /api/v1/decks/{deck_id}/add`: all the words of a list, or some, become cards.
pub async fn add(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    Path(deck_id): Path<String>,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let deck_id = parse_id(&deck_id)?;
    let bytes = read_body(body).await?;
    let action = || add_to_cards(&state, user_id, deck_id, &bytes);
    write(
        &state,
        user_id,
        "POST",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}
