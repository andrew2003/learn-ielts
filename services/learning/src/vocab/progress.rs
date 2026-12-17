//! The vocabulary statistics of one learner (F07-R13). Pure: no database, no clock.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Value, json};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::Memory;
use super::card::stage;
use super::schedule::local_date;

/// Study days the retention looks back over, today included.
pub const RETENTION_DAYS: i64 = 30;
const FORECAST_DAYS: i64 = 14;
/// Under this many reviews a rate says nothing and is not shown.
const MIN_REVIEWS: u32 = 30;
const MAX_WEAK_TOPICS: usize = 5;

pub struct Schedule {
    pub memory: Memory,
    pub enabled: bool,
    pub reps: i32,
    pub stability: Option<f32>,
    pub due_at: Option<OffsetDateTime>,
}

/// A live word card.
pub struct Word {
    pub id: Uuid,
    pub state: String,
    pub topic: Option<String>,
    pub memories: Vec<Schedule>,
}

/// A review that counts.
pub struct Counted {
    pub card_id: Uuid,
    pub memory: Memory,
    pub recalled: bool,
    /// Inside the days of the retention.
    pub recent: bool,
    /// The newest that counts for this card and memory.
    pub latest: bool,
}

#[derive(Default, Clone, Copy)]
struct Tally {
    reviews: u32,
    recalled: u32,
}

impl Tally {
    fn add(&mut self, recalled: bool) {
        self.reviews += 1;
        self.recalled += u32::from(recalled);
    }

    fn rate(self) -> Option<f64> {
        (self.reviews >= MIN_REVIEWS).then(|| f64::from(self.recalled) / f64::from(self.reviews))
    }
}

pub fn statistics(words: &[Word], counted: &[Counted], now: OffsetDateTime) -> Value {
    let today = local_date(now);
    let topics: HashMap<Uuid, &str> = words
        .iter()
        .filter_map(|word| Some((word.id, word.topic.as_deref()?)))
        .collect();
    let mut states: BTreeMap<&str, u32> = ["new", "learning", "review", "known", "suspended"]
        .into_iter()
        .map(|name| (name, 0))
        .collect();
    let mut due_now = [0_u32; 3];
    let mut forecast: BTreeMap<Date, u32> = (0..FORECAST_DAYS)
        .map(|days| (today + Duration::days(days), 0))
        .collect();
    for word in words {
        let shown = match word.state.as_str() {
            "suspended" => "suspended",
            "known" => "known",
            _ => {
                let memories: Vec<_> = word
                    .memories
                    .iter()
                    .map(|memory| (memory.reps, memory.stability, memory.enabled))
                    .collect();
                stage(&memories)
            }
        };
        *states.entry(shown).or_default() += 1;
        if word.state != "active" {
            continue;
        }
        for schedule in &word.memories {
            let Some(due_at) = schedule.due_at else {
                continue;
            };
            if !schedule.enabled || schedule.reps == 0 {
                continue;
            }
            if due_at <= now {
                due_now[index(schedule.memory)] += 1;
            }
            // What is overdue waits for today.
            if let Some(count) = forecast.get_mut(&local_date(due_at).max(today)) {
                *count += 1;
            }
        }
    }

    let mut all = Tally::default();
    let mut by_memory = [Tally::default(); 3];
    let mut by_topic: BTreeMap<&str, Tally> = BTreeMap::new();
    let mut read = HashSet::new();
    let mut not_heard = HashSet::new();
    for review in counted {
        if review.recent {
            all.add(review.recalled);
            by_memory[index(review.memory)].add(review.recalled);
            if let Some(topic) = topics.get(&review.card_id) {
                by_topic.entry(topic).or_default().add(review.recalled);
            }
        }
        match (review.latest, review.memory, review.recalled) {
            (true, Memory::Read, true) => {
                read.insert(review.card_id);
            }
            (true, Memory::Listen, false) => {
                not_heard.insert(review.card_id);
            }
            _ => {}
        }
    }
    let read_not_heard = words
        .iter()
        .filter(|word| {
            word.state == "active" && read.contains(&word.id) && not_heard.contains(&word.id)
        })
        .count();
    let mut weak: Vec<(&str, u32, f64)> = by_topic
        .into_iter()
        .filter_map(|(topic, tally)| Some((topic, tally.reviews, tally.rate()?)))
        .collect();
    weak.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.0.cmp(b.0)));

    let memories = [Memory::Read, Memory::Listen, Memory::Use].map(|memory| {
        let tally = by_memory[index(memory)];
        json!({
            "memory": memory.as_str(),
            "due_count": due_now[index(memory)],
            "reviews_30d": tally.reviews,
            "rate": tally.rate(),
        })
    });

    json!({
        "states": states,
        "retention_30d": {"reviews": all.reviews, "rate": all.rate()},
        "by_memory": memories,
        "read_not_heard_count": read_not_heard,
        "weak_topics": weak
            .into_iter()
            .take(MAX_WEAK_TOPICS)
            .map(|(topic, reviews, rate)| json!({"topic": topic, "reviews": reviews, "rate": rate}))
            .collect::<Vec<_>>(),
        "forecast": forecast
            .into_iter()
            .map(|(date, due_count)| json!({"date": date.to_string(), "due_count": due_count}))
            .collect::<Vec<_>>(),
    })
}

fn index(memory: Memory) -> usize {
    match memory {
        Memory::Read => 0,
        Memory::Listen => 1,
        Memory::Use => 2,
    }
}
