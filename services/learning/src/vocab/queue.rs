//! What to review today (F07-R03, F07-R12): the share of the backlog, the new words and their
//! order. Pure: no database, no clock.

use std::collections::VecDeque;

use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::Memory;
use super::card::Origin;
use super::schedule::local_date;

/// Items in one answer.
pub const PAGE: usize = 20;
/// Words started on one study day.
const NEW_WORDS_PER_DAY: usize = 10;
/// The share of a day without a time limit: at least this many, and a week clears the backlog.
const DAILY_SHARE: usize = 60;
const SPREAD_OVER_DAYS: usize = 7;
pub const REVIEW_SECONDS: usize = 30;
const NEW_WORD_SECONDS: usize = 60;

/// An enabled memory of a card.
#[derive(Debug, Clone, Copy)]
pub struct State {
    pub memory: Memory,
    pub reps: i32,
    pub due_at: Option<OffsetDateTime>,
    pub scheduled_due_at: Option<OffsetDateTime>,
}

/// An active card of the learner.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub card_id: Uuid,
    pub created_at: OffsetDateTime,
    pub origin: Origin,
    /// One of its sentences came from the error log.
    pub error_context: bool,
    /// The study day of its first review; `None` for a new word.
    pub first_day: Option<Date>,
    pub memories: Vec<State>,
}

/// What the learner already did on this study day, on any card.
#[derive(Debug, Clone, Copy, Default)]
pub struct Done {
    /// Memories reviewed today of words started before today.
    pub reviews: usize,
    /// Words whose first review is today.
    pub new_words: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub card_id: Uuid,
    pub memory: Memory,
    /// The memory was never reviewed.
    pub is_new: bool,
}

#[derive(Debug, PartialEq)]
pub struct Plan {
    /// Everything left for today, in order.
    pub slots: Vec<Slot>,
    pub due_count: usize,
    pub new_count: usize,
    /// Days the backlog needs; 0 when today's share covers it.
    pub spread_days: usize,
    pub estimated_minutes: usize,
}

impl Candidate {
    fn has_error(&self) -> bool {
        self.origin == Origin::Error || self.error_context
    }
}

pub fn plan(cards: &[Candidate], done: Done, minutes: Option<u32>, now: OffsetDateTime) -> Plan {
    let today = local_date(now);
    let mut relearning = Vec::new();
    let mut rest = Vec::new();
    let mut due = Vec::new();
    let mut new_words = Vec::new();
    for card in cards {
        if card.first_day.is_none() {
            let rank = match card.origin {
                _ if card.has_error() => 0,
                Origin::Deck => 2,
                _ => 1,
            };
            new_words.push(((rank, card.created_at, card.card_id), card));
            continue;
        }
        let started_today = card.first_day.is_some_and(|day| day >= today);
        for state in &card.memories {
            let slot = Slot {
                card_id: card.card_id,
                memory: state.memory,
                is_new: state.reps == 0,
            };
            let order = |at: OffsetDateTime| (at, card.card_id, state.memory);
            if state.reps == 0 {
                if started_today {
                    rest.push((order(card.created_at), slot));
                } else {
                    due.push(((!card.has_error(), order(card.created_at)), slot));
                }
                continue;
            }
            let Some(due_at) = state.due_at.filter(|due_at| *due_at <= now) else {
                continue;
            };
            // Forgotten today: the date the schedule chose is still ahead.
            let forgot = state.scheduled_due_at.is_some_and(|date| due_at < date);
            if forgot && local_date(due_at) == today {
                relearning.push((order(due_at), slot));
            } else {
                due.push(((!card.has_error(), order(due_at)), slot));
            }
        }
    }
    relearning.sort_by_key(|(key, _)| *key);
    rest.sort_by_key(|(key, _)| *key);
    due.sort_by_key(|(key, _)| *key);
    new_words.sort_by_key(|(key, _)| *key);

    let backlog = due.len() + done.reviews;
    let share = match minutes {
        // Thirty seconds each.
        Some(minutes) => minutes as usize * 2,
        None => DAILY_SHARE.max(backlog.div_ceil(SPREAD_OVER_DAYS)),
    };
    let due_taken = share.saturating_sub(done.reviews).min(due.len());
    let spread_days = if backlog > share {
        backlog.div_ceil(share.max(1))
    } else {
        0
    };
    let mut allowed = NEW_WORDS_PER_DAY.saturating_sub(done.new_words);
    if let Some(minutes) = minutes {
        let left = (minutes as usize * 60).saturating_sub(due_taken * REVIEW_SECONDS);
        allowed = allowed.min(left / NEW_WORD_SECONDS);
    }
    let new_count = allowed.min(new_words.len());
    let due_count = relearning.len() + rest.len() + due_taken;

    let new_slots = new_words.iter().take(new_count).flat_map(|(_, card)| {
        card.memories.iter().map(|state| Slot {
            card_id: card.card_id,
            memory: state.memory,
            is_new: true,
        })
    });
    let ordered: VecDeque<Slot> = relearning
        .into_iter()
        .map(|(_, slot)| slot)
        .chain(rest.into_iter().map(|(_, slot)| slot))
        .chain(due.into_iter().take(due_taken).map(|(_, slot)| slot))
        .chain(new_slots)
        .collect();
    let seconds = due_count * REVIEW_SECONDS + new_count * NEW_WORD_SECONDS;
    Plan {
        slots: spaced(ordered),
        due_count,
        new_count,
        spread_days,
        estimated_minutes: seconds.div_ceil(60),
    }
}

/// Keeps the order, except that two memories of one card are not put next to each other while
/// something else can go between them.
fn spaced(mut waiting: VecDeque<Slot>) -> Vec<Slot> {
    let mut out: Vec<Slot> = Vec::with_capacity(waiting.len());
    while !waiting.is_empty() {
        let last = out.last().map(|slot| slot.card_id);
        let next = waiting.iter().position(|slot| Some(slot.card_id) != last);
        let Some(slot) = waiting.remove(next.unwrap_or(0)) else {
            break;
        };
        let other = |at: usize| out.get(at).is_none_or(|near| near.card_id != slot.card_id);
        let gap = next.map_or_else(
            // Only this card is left: go back to the latest place with other cards around.
            || {
                (0..out.len())
                    .rev()
                    .find(|&at| other(at) && (at == 0 || other(at - 1)))
            },
            |_| None,
        );
        match gap {
            Some(at) => out.insert(at, slot),
            None => out.push(slot),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;

    fn slot(card: u128, memory: Memory) -> Slot {
        Slot {
            card_id: Uuid::from_u128(card),
            memory,
            is_new: false,
        }
    }

    fn cards_of(slots: &[Slot]) -> Vec<u128> {
        slots.iter().map(|slot| slot.card_id.as_u128()).collect()
    }

    #[test]
    fn f07_r03_memories_of_one_card_are_kept_apart() {
        let spread = |cards: &[u128]| {
            cards_of(&spaced(
                cards.iter().map(|c| slot(*c, Memory::Read)).collect(),
            ))
        };
        assert_eq!(spread(&[1, 1, 2, 2]), [1, 2, 1, 2]);
        assert_eq!(spread(&[1, 2, 3, 3]), [1, 3, 2, 3]);
        assert_eq!(spread(&[1, 1]), [1, 1], "nothing can go between");
        assert_eq!(spread(&[1, 1, 1, 2]), [1, 2, 1, 1]);
    }

    #[test]
    fn f07_r03_a_large_backlog_is_cleared_in_a_week() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(20_000);
        let then = now - Duration::days(30);
        let cards: Vec<Candidate> = (0..700_u128)
            .map(|number| Candidate {
                card_id: Uuid::from_u128(number),
                created_at: then,
                origin: Origin::Manual,
                error_context: false,
                first_day: Some(local_date(then)),
                memories: vec![State {
                    memory: Memory::Read,
                    reps: 1,
                    due_at: Some(then),
                    scheduled_due_at: Some(then),
                }],
            })
            .collect();
        let plan = plan(&cards, Done::default(), None, now);
        assert_eq!(
            (plan.due_count, plan.spread_days, plan.estimated_minutes),
            (100, 7, 50)
        );
    }
}
