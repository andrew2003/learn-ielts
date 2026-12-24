//! The review log and the schedule kept from it. Rows of the log are only added; the state of a
//! memory is always the replay of its whole log. Every query carries `user_id`.

use std::collections::{BTreeSet, HashMap, HashSet};

use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Postgres, Row, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::{StoreError, fsrs_params, sync};
use crate::sync::{CLOCK_LEEWAY, DeviceClock};
use crate::vocab::schedule::{self, LogEntry, Op, Parameters, Retention};
use crate::vocab::{Game, Memory, Rating};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewReview {
    pub op_id: Uuid,
    pub card_id: Uuid,
    pub memory: Memory,
    pub game: Game,
    pub rating: Rating,
    pub elapsed_ms: i32,
    pub reviewed_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewUndo {
    pub op_id: Uuid,
    /// The review this cancels.
    pub undo_op_id: Uuid,
    pub reviewed_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Review(NewReview),
    Undo(NewUndo),
}

impl Item {
    pub fn op_id(&self) -> Uuid {
        match self {
            Self::Review(review) => review.op_id,
            Self::Undo(undo) => undo.op_id,
        }
    }

    fn reviewed_at(&self) -> OffsetDateTime {
        match self {
            Self::Review(review) => review.reviewed_at,
            Self::Undo(undo) => undo.reviewed_at,
        }
    }

    /// The item with its time corrected, and the id of a merged card replaced by the card it
    /// became.
    fn resolved(&self, reviewed_at: OffsetDateTime, aliases: &HashMap<Uuid, Uuid>) -> Self {
        match self {
            Self::Review(review) => Self::Review(NewReview {
                reviewed_at,
                card_id: *aliases.get(&review.card_id).unwrap_or(&review.card_id),
                ..review.clone()
            }),
            Self::Undo(undo) => Self::Undo(NewUndo {
                reviewed_at,
                ..undo.clone()
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    FutureTime,
    UnknownCard,
    UnknownOp,
}

impl Rejection {
    pub fn code(self) -> &'static str {
        match self {
            Self::FutureTime => "FUTURE_TIME",
            Self::UnknownCard => "UNKNOWN_CARD",
            Self::UnknownOp => "UNKNOWN_OP",
        }
    }
}

/// The new state of one memory that the call touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Touched {
    pub card_id: Uuid,
    pub memory: Memory,
    /// `None` when an undo left no review.
    pub due_at: Option<OffsetDateTime>,
}

/// One answer per item: a wrong item never makes the others fail.
#[derive(Debug, Default)]
pub struct Outcome {
    pub applied: Vec<Uuid>,
    pub duplicates: Vec<Uuid>,
    pub rejected: Vec<(Uuid, Rejection)>,
    pub states: Vec<Touched>,
}

/// The card and memory an op belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Pair {
    card_id: Uuid,
    memory: Memory,
}

/// An op that is in the log, or about to be.
#[derive(Debug, Clone, Copy)]
struct Known {
    pair: Pair,
    is_review: bool,
}

#[derive(Debug, Clone, Copy)]
enum Verdict {
    Add(Pair),
    Duplicate(Pair),
    Reject(Rejection),
}

/// Adds reviews and undos of `user_id` to the log and recomputes what they touched. The caller
/// commits.
pub async fn record(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    items: &[Item],
    now: OffsetDateTime,
) -> Result<Outcome, StoreError> {
    record_from(tx, user_id, items, DeviceClock::default(), now).await
}

/// The same for the items of a device whose clock is off by `clock`: their times are corrected,
/// and the reported ones are kept next to them. A review may name the id a device gave to a card
/// that was merged; it belongs to the card that stayed.
pub async fn record_from(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    items: &[Item],
    clock: DeviceClock,
    now: OffsetDateTime,
) -> Result<Outcome, StoreError> {
    let reported: Vec<Option<OffsetDateTime>> = items
        .iter()
        .map(|item| clock.original(item.reviewed_at()))
        .collect();
    let card_ids: Vec<Uuid> = items
        .iter()
        .filter_map(|item| match item {
            Item::Review(review) => Some(review.card_id),
            Item::Undo(_) => None,
        })
        .collect();
    let aliases = sync::aliases(tx, user_id, &card_ids).await?;
    let items: Vec<Item> = items
        .iter()
        .map(|item| item.resolved(clock.correct(item.reviewed_at()), &aliases))
        .collect();
    let items = items.as_slice();
    let verdicts = judge(tx, user_id, items, now).await?;
    let pairs: BTreeSet<Pair> = verdicts
        .iter()
        .filter_map(|verdict| match verdict {
            Verdict::Add(pair) | Verdict::Duplicate(pair) => Some(*pair),
            Verdict::Reject(_) => None,
        })
        .collect();
    // Lock before writing: two devices at once then replay one after the other, and the second
    // sees the reviews of the first.
    lock(tx, user_id, &pairs).await?;

    let mut outcome = Outcome::default();
    let mut changed = HashSet::new();
    for ((item, device_at), verdict) in items.iter().zip(reported).zip(verdicts) {
        match verdict {
            Verdict::Add(pair) => {
                if insert(tx, user_id, item, pair, device_at, now).await? {
                    changed.insert((pair.card_id, pair.memory));
                    outcome.applied.push(item.op_id());
                } else {
                    outcome.duplicates.push(item.op_id());
                }
            }
            Verdict::Duplicate(_) => outcome.duplicates.push(item.op_id()),
            Verdict::Reject(reason) => outcome.rejected.push((item.op_id(), reason)),
        }
    }
    let higher = higher_retention(tx, user_id, &pairs).await?;
    let parameters = fsrs_params::active(tx, user_id).await?;
    for pair in pairs {
        let retention = if higher.contains(&pair.card_id) {
            Retention::Higher
        } else {
            Retention::Usual
        };
        // A repeated op adds nothing: its date stays, also after new parameters were fitted.
        let due_at = if changed.contains(&(pair.card_id, pair.memory)) {
            reschedule(tx, user_id, pair, retention, &parameters).await?
        } else {
            stored_due(tx, user_id, pair).await?
        };
        outcome.states.push(Touched {
            card_id: pair.card_id,
            memory: pair.memory,
            due_at,
        });
    }
    Ok(outcome)
}

/// What to do with each item, in the order of the batch. Within a batch the first item of an
/// op wins whatever its kind: the later ones are refused by the insert and count as duplicates.
/// A rejected item claims nothing.
async fn judge(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    items: &[Item],
    now: OffsetDateTime,
) -> Result<Vec<Verdict>, StoreError> {
    let mut op_ids = Vec::new();
    let mut card_ids = Vec::new();
    for item in items {
        op_ids.push(item.op_id());
        match item {
            Item::Review(review) => card_ids.push(review.card_id),
            Item::Undo(undo) => op_ids.push(undo.undo_op_id),
        }
    }
    let stored = stored_ops(tx, user_id, &op_ids).await?;
    // A deleted card still takes the reviews made before the device heard of it.
    let owned: HashSet<Uuid> =
        sqlx::query_scalar("SELECT id FROM cards WHERE user_id = $1 AND id = ANY($2)")
            .bind(user_id)
            .bind(&card_ids)
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect();

    let mut judge = Judge::new(items, stored, owned, now);
    Ok((0..items.len()).map(|index| judge.decide(index)).collect())
}

/// The verdicts of one batch. An undo may cancel a review listed later in the same batch, so a
/// verdict may need another one first.
struct Judge<'a> {
    items: &'a [Item],
    stored: HashMap<Uuid, Known>,
    owned: HashSet<Uuid>,
    now: OffsetDateTime,
    /// The places of each op in the batch, in order.
    places: HashMap<Uuid, Vec<usize>>,
    verdicts: Vec<Option<Verdict>>,
    deciding: Vec<bool>,
}

impl<'a> Judge<'a> {
    fn new(
        items: &'a [Item],
        stored: HashMap<Uuid, Known>,
        owned: HashSet<Uuid>,
        now: OffsetDateTime,
    ) -> Self {
        let mut places: HashMap<Uuid, Vec<usize>> = HashMap::new();
        for (index, item) in items.iter().enumerate() {
            places.entry(item.op_id()).or_default().push(index);
        }
        Self {
            items,
            stored,
            owned,
            now,
            places,
            verdicts: vec![None; items.len()],
            deciding: vec![false; items.len()],
        }
    }

    fn decide(&mut self, index: usize) -> Verdict {
        if let Some(verdict) = self.verdicts[index] {
            return verdict;
        }
        // Undos that cancel each other in a loop cancel nothing.
        if self.deciding[index] {
            return Verdict::Reject(Rejection::UnknownOp);
        }
        self.deciding[index] = true;
        let item = &self.items[index];
        let verdict = if let Some(known) = self.stored.get(&item.op_id()) {
            Verdict::Duplicate(known.pair)
        } else {
            match item {
                Item::Review(review) => {
                    if review.reviewed_at > self.now + CLOCK_LEEWAY {
                        Verdict::Reject(Rejection::FutureTime)
                    } else if !self.owned.contains(&review.card_id) {
                        Verdict::Reject(Rejection::UnknownCard)
                    } else {
                        Verdict::Add(Pair {
                            card_id: review.card_id,
                            memory: review.memory,
                        })
                    }
                }
                Item::Undo(undo) => {
                    if undo.reviewed_at > self.now + CLOCK_LEEWAY {
                        Verdict::Reject(Rejection::FutureTime)
                    } else if undo.undo_op_id == undo.op_id {
                        Verdict::Reject(Rejection::UnknownOp)
                    } else {
                        self.target(undo.undo_op_id)
                            .map_or(Verdict::Reject(Rejection::UnknownOp), Verdict::Add)
                    }
                }
            }
        };
        self.deciding[index] = false;
        self.verdicts[index] = Some(verdict);
        verdict
    }

    /// The card and memory of the review an undo cancels: in the log, or the first item of
    /// that op in the batch that is added.
    fn target(&mut self, op_id: Uuid) -> Option<Pair> {
        if let Some(known) = self.stored.get(&op_id) {
            return known.is_review.then_some(known.pair);
        }
        let places = self.places.get(&op_id).cloned().unwrap_or_default();
        for place in places {
            if let Verdict::Add(pair) = self.decide(place) {
                return matches!(self.items[place], Item::Review(_)).then_some(pair);
            }
        }
        None
    }
}

/// Which of these ops the log of this learner already holds.
async fn stored_ops(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    op_ids: &[Uuid],
) -> Result<HashMap<Uuid, Known>, StoreError> {
    let rows = sqlx::query(
        "SELECT op_id, card_id, memory, undo_op_id IS NULL AS is_review FROM reviews \
         WHERE user_id = $1 AND op_id = ANY($2)",
    )
    .bind(user_id)
    .bind(op_ids)
    .fetch_all(&mut **tx)
    .await?;
    rows.iter()
        .map(|row| {
            let memory: String = row.try_get("memory")?;
            let known = Known {
                pair: Pair {
                    card_id: row.try_get("card_id")?,
                    memory: Memory::parse(&memory).ok_or(StoreError::Corrupt)?,
                },
                is_review: row.try_get("is_review")?,
            };
            Ok((row.try_get("op_id")?, known))
        })
        .collect()
}

/// Locks the memory rows, always in the same order so that two calls cannot block each other.
async fn lock(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    pairs: &BTreeSet<Pair>,
) -> Result<(), StoreError> {
    let card_ids: Vec<Uuid> = pairs.iter().map(|pair| pair.card_id).collect();
    let memories: Vec<&str> = pairs.iter().map(|pair| pair.memory.as_str()).collect();
    sqlx::query(
        "SELECT card_id FROM card_memories WHERE user_id = $1 \
         AND (card_id, memory) IN (SELECT * FROM UNNEST($2::uuid[], $3::text[])) \
         ORDER BY card_id, memory FOR UPDATE",
    )
    .bind(user_id)
    .bind(&card_ids)
    .bind(&memories)
    .fetch_all(&mut **tx)
    .await?;
    Ok(())
}

/// Adds one row to the log. `false` when the op was added meanwhile.
async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    item: &Item,
    pair: Pair,
    device_at: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let (review, undone, reviewed_at) = match item {
        Item::Review(review) => (Some(review), None, review.reviewed_at),
        Item::Undo(undo) => (None, Some(undo.undo_op_id), undo.reviewed_at),
    };
    let local_date: Date = schedule::local_date(reviewed_at);
    let added = sqlx::query(
        "INSERT INTO reviews (user_id, op_id, card_id, memory, game, rating, elapsed_ms, \
         reviewed_at, local_date, undo_op_id, received_at, device_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
         ON CONFLICT (user_id, op_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(item.op_id())
    .bind(pair.card_id)
    .bind(pair.memory.as_str())
    .bind(review.map(|review| review.game.as_str()))
    .bind(review.map(|review| review.rating.as_str()))
    .bind(review.map(|review| review.elapsed_ms))
    .bind(reviewed_at)
    .bind(local_date)
    .bind(undone)
    .bind(now)
    .bind(device_at)
    .execute(&mut **tx)
    .await?;
    Ok(added.rows_affected() == 1)
}

fn entry_of(row: &PgRow) -> Result<LogEntry, StoreError> {
    let undo_op_id: Option<Uuid> = row.try_get("undo_op_id")?;
    let op = match undo_op_id {
        Some(undo_op_id) => Op::Undo { undo_op_id },
        None => {
            let game: String = row.try_get("game")?;
            let rating: String = row.try_get("rating")?;
            Op::Review {
                game: Game::parse(&game).ok_or(StoreError::Corrupt)?,
                rating: Rating::parse(&rating).ok_or(StoreError::Corrupt)?,
            }
        }
    };
    Ok(LogEntry {
        op_id: row.try_get("op_id")?,
        reviewed_at: row.try_get("reviewed_at")?,
        local_date: row.try_get("local_date")?,
        op,
    })
}

/// The whole log of each memory of these cards.
pub async fn logs_of(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_ids: &[Uuid],
) -> Result<HashMap<(Uuid, Memory), Vec<LogEntry>>, StoreError> {
    let rows = sqlx::query(
        "SELECT card_id, memory, op_id, reviewed_at, local_date, game, rating, undo_op_id \
         FROM reviews WHERE user_id = $1 AND card_id = ANY($2)",
    )
    .bind(user_id)
    .bind(card_ids)
    .fetch_all(conn)
    .await?;
    let mut logs: HashMap<(Uuid, Memory), Vec<LogEntry>> = HashMap::new();
    for row in &rows {
        let memory: String = row.try_get("memory")?;
        let memory = Memory::parse(&memory).ok_or(StoreError::Corrupt)?;
        logs.entry((row.try_get("card_id")?, memory))
            .or_default()
            .push(entry_of(row)?);
    }
    Ok(logs)
}

/// The cards among these that are asked again sooner: the collocations that Vietnamese puts
/// differently.
async fn higher_retention(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    pairs: &BTreeSet<Pair>,
) -> Result<HashSet<Uuid>, StoreError> {
    let card_ids: Vec<Uuid> = pairs.iter().map(|pair| pair.card_id).collect();
    Ok(sqlx::query_scalar(
        "SELECT card_id FROM collocations \
         WHERE user_id = $1 AND card_id = ANY($2) AND l1_match = 'different'",
    )
    .bind(user_id)
    .bind(card_ids)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect())
}

async fn stored_due(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    pair: Pair,
) -> Result<Option<OffsetDateTime>, StoreError> {
    Ok(sqlx::query_scalar::<_, Option<OffsetDateTime>>(
        "SELECT due_at FROM card_memories WHERE user_id = $1 AND card_id = $2 AND memory = $3",
    )
    .bind(user_id)
    .bind(pair.card_id)
    .bind(pair.memory.as_str())
    .fetch_optional(&mut **tx)
    .await?
    .flatten())
}

/// Replays the whole log of one memory and stores the result; the new due date.
async fn reschedule(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    pair: Pair,
    retention: Retention,
    parameters: &Parameters,
) -> Result<Option<OffsetDateTime>, StoreError> {
    let rows = sqlx::query(
        "SELECT op_id, reviewed_at, local_date, game, rating, undo_op_id FROM reviews \
         WHERE user_id = $1 AND card_id = $2 AND memory = $3",
    )
    .bind(user_id)
    .bind(pair.card_id)
    .bind(pair.memory.as_str())
    .fetch_all(&mut **tx)
    .await?;
    let log = rows.iter().map(entry_of).collect::<Result<Vec<_>, _>>()?;
    let state =
        schedule::replay_using(&log, retention, parameters).map_err(|_| StoreError::Corrupt)?;
    sqlx::query(
        "UPDATE card_memories SET stability = $4, stability_fast = $5, difficulty = $6, \
         due_at = $7, scheduled_due_at = $8, last_scheduled_day = $9, reps = $10, lapses = $11, \
         params_version = $12 WHERE user_id = $1 AND card_id = $2 AND memory = $3",
    )
    .bind(user_id)
    .bind(pair.card_id)
    .bind(pair.memory.as_str())
    .bind(state.map(|state| state.stability))
    .bind(state.map(|state| state.stability_fast))
    .bind(state.map(|state| state.difficulty))
    .bind(state.map(|state| state.due_at))
    .bind(state.map(|state| state.scheduled_due_at))
    .bind(state.map(|state| state.last_scheduled_day))
    .bind(state.map_or(0, |state| state.reps))
    .bind(state.map_or(0, |state| state.lapses))
    .bind(state.map(|state| state.params_version))
    .execute(&mut **tx)
    .await?;
    Ok(state.map(|state| state.due_at))
}
