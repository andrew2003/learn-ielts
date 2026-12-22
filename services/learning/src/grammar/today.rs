//! What to study in grammar today (F08-R03): the repeated errors, the reviews that are due and
//! at most one new lesson, each with a reason. Pure: the caller reads the map, the standing and
//! the error counts and gives them in.

use time::OffsetDateTime;

use super::Mastery;
use crate::planner::Reason;
use crate::store::grammar::MapEntry;
use crate::store::grammar_errors::Repeated;

/// Most repeated-error items.
pub const MAX_REPEATED: usize = 3;
/// Most review items.
pub const MAX_REVIEWS: usize = 5;
pub const LESSON_MINUTES: u32 = 10;
pub const REVIEW_MINUTES: u32 = 5;
pub const REPEATED_MINUTES: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    NewLesson,
    Review,
    RepeatedError,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NewLesson => "new_lesson",
            Self::Review => "review",
            Self::RepeatedError => "repeated_error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    pub topic_code: String,
    pub mastery: Option<Mastery>,
    pub minutes: u32,
    pub reason: Reason,
    /// The code behind a repeated error.
    pub error_code: Option<String>,
    /// The count behind a repeated error.
    pub count: i64,
}

pub struct Input<'a> {
    /// Every topic, in the order of the learner.
    pub topics: &'a [MapEntry],
    pub repeated: &'a [Repeated],
    /// The level the learner was placed at; 1 when none.
    pub placed_level: i16,
    pub now: OffsetDateTime,
}

/// The topic a repeated code opens: a topic with a lesson whose codes hold it; the one the
/// learner started with the lowest map position, else the one with the lowest map position.
fn topic_of<'a>(topics: &'a [MapEntry], code: &str) -> Option<&'a MapEntry> {
    let mut found: Vec<&MapEntry> = topics
        .iter()
        .filter(|topic| topic.available && topic.error_codes.iter().any(|own| own == code))
        .collect();
    found.sort_by_key(|topic| topic.position);
    found
        .iter()
        .find(|topic| topic.mastery.is_some())
        .or_else(|| found.first())
        .copied()
}

pub fn build(input: &Input<'_>) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    let used = |items: &[Item], code: &str| items.iter().any(|item| item.topic_code == code);

    for repeated in input.repeated {
        if items.len() >= MAX_REPEATED {
            break;
        }
        let Some(topic) = topic_of(input.topics, &repeated.code) else {
            continue;
        };
        if used(&items, &topic.code) {
            continue;
        }
        items.push(Item {
            kind: Kind::RepeatedError,
            topic_code: topic.code.clone(),
            mastery: topic.mastery,
            minutes: REPEATED_MINUTES,
            reason: Reason::repeated_error(
                repeated.count,
                Some(repeated.code.clone()),
                Some(topic.code.clone()),
            ),
            error_code: Some(repeated.code.clone()),
            count: repeated.count,
        });
    }

    let mut due: Vec<&MapEntry> = input
        .topics
        .iter()
        .filter(|topic| {
            topic.available
                && topic.mastery.is_some()
                && topic.next_review_at.is_some_and(|at| at <= input.now)
        })
        .collect();
    due.sort_by_key(|topic| (topic.next_review_at, topic.position));
    let mut reviews = 0;
    for topic in due {
        if reviews >= MAX_REVIEWS {
            break;
        }
        if used(&items, &topic.code) {
            continue;
        }
        reviews += 1;
        items.push(Item {
            kind: Kind::Review,
            topic_code: topic.code.clone(),
            mastery: topic.mastery,
            minutes: REVIEW_MINUTES,
            reason: Reason::review_due(1, Some(topic.code.clone())),
            error_code: None,
            count: 1,
        });
    }

    let fresh = |topic: &&MapEntry| {
        topic.available && topic.mastery.is_none() && !used(&items, &topic.code)
    };
    let next = input
        .topics
        .iter()
        .filter(fresh)
        .find(|topic| topic.level >= input.placed_level)
        .or_else(|| input.topics.iter().find(fresh));
    if let Some(topic) = next {
        let code = topic.code.clone();
        items.push(Item {
            kind: Kind::NewLesson,
            reason: Reason::next_topic(&code),
            topic_code: code,
            mastery: None,
            minutes: LESSON_MINUTES,
            error_code: None,
            count: 0,
        });
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    fn topic(code: &str, level: i16, position: i32, errors: &[&str]) -> MapEntry {
        MapEntry {
            code: code.to_owned(),
            level,
            position,
            title_vi: "Chu diem".to_owned(),
            title_en: "Topic".to_owned(),
            error_codes: errors.iter().map(|c| (*c).to_owned()).collect(),
            prerequisites: Vec::new(),
            available: true,
            mastery: None,
            next_review_at: None,
        }
    }

    fn now() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
    }

    fn run(topics: &[MapEntry], repeated: &[(&str, i64)], placed: i16) -> Vec<(Kind, String)> {
        let repeated: Vec<Repeated> = repeated
            .iter()
            .map(|(code, count)| Repeated {
                code: (*code).to_owned(),
                count: *count,
            })
            .collect();
        build(&Input {
            topics,
            repeated: &repeated,
            placed_level: placed,
            now: now(),
        })
        .into_iter()
        .map(|item| (item.kind, item.topic_code))
        .collect()
    }

    #[test]
    fn f08_r03_repeated_then_reviews_then_one_new_lesson_each_topic_once() {
        let mut topics = vec![
            topic("GR-1-01", 1, 1, &["SVA-01"]),
            topic("GR-1-02", 1, 2, &["ART-01"]),
            topic("GR-1-03", 1, 3, &[]),
            topic("GR-1-04", 1, 4, &[]),
        ];
        topics[0].mastery = Some(Mastery::Learning);
        topics[0].next_review_at = Some(now() - Duration::days(1));
        topics[1].mastery = Some(Mastery::Learning);
        topics[1].next_review_at = Some(now() - Duration::hours(1));
        let found = run(&topics, &[("SVA-01", 4)], 1);
        assert_eq!(
            found,
            [
                (Kind::RepeatedError, "GR-1-01".to_owned()),
                (Kind::Review, "GR-1-02".to_owned()),
                (Kind::NewLesson, "GR-1-03".to_owned()),
            ]
        );
    }

    #[test]
    fn f08_r03_a_code_with_no_topic_or_no_lesson_gives_no_item() {
        let mut topics = vec![topic("GR-1-01", 1, 1, &["SVA-01"])];
        assert_eq!(
            run(&topics, &[("XXX-01", 5)], 1),
            [(Kind::NewLesson, "GR-1-01".to_owned())]
        );
        topics[0].available = false;
        assert!(run(&topics, &[("SVA-01", 5)], 1).is_empty());
    }

    #[test]
    fn f08_r03_the_started_topic_with_the_lowest_position_opens_the_code() {
        let mut topics = vec![
            topic("GR-1-01", 1, 1, &["ART-01"]),
            topic("GR-1-02", 1, 2, &["ART-01"]),
            topic("GR-1-03", 1, 3, &["ART-01"]),
        ];
        topics[1].mastery = Some(Mastery::Learning);
        topics[2].mastery = Some(Mastery::Learning);
        assert_eq!(
            run(&topics, &[("ART-01", 3)], 1)[0],
            (Kind::RepeatedError, "GR-1-02".to_owned())
        );
        topics[1].mastery = None;
        topics[2].mastery = None;
        assert_eq!(
            run(&topics, &[("ART-01", 3)], 1)[0],
            (Kind::RepeatedError, "GR-1-01".to_owned())
        );
    }

    #[test]
    fn f08_r03_at_most_three_repeated_and_five_reviews() {
        let mut topics: Vec<MapEntry> = (1..=10)
            .map(|n| topic(&format!("GR-1-{n:02}"), 1, n, &[]))
            .collect();
        for entry in &mut topics[..7] {
            entry.mastery = Some(Mastery::Learning);
            entry.next_review_at = Some(now() - Duration::hours(1));
        }
        for (index, code) in ["AAA-01", "BBB-01", "CCC-01", "DDD-01"].iter().enumerate() {
            topics[7 + index.min(2)]
                .error_codes
                .push((*code).to_owned());
        }
        let found = run(
            &topics,
            &[("AAA-01", 9), ("BBB-01", 8), ("CCC-01", 7), ("DDD-01", 6)],
            1,
        );
        let repeated = found
            .iter()
            .filter(|(k, _)| *k == Kind::RepeatedError)
            .count();
        let reviews = found.iter().filter(|(k, _)| *k == Kind::Review).count();
        assert_eq!((repeated, reviews), (3, 5));
    }

    #[test]
    fn f08_r03_the_new_lesson_starts_at_the_placed_level_and_falls_back() {
        let topics = vec![
            topic("GR-1-01", 1, 1, &[]),
            topic("GR-2-01", 2, 2, &[]),
            topic("GR-3-01", 3, 3, &[]),
        ];
        assert_eq!(run(&topics, &[], 3)[0].1, "GR-3-01");
        assert_eq!(run(&topics, &[], 2)[0].1, "GR-2-01");
        let mut started = topics.clone();
        started[2].mastery = Some(Mastery::Learning);
        assert_eq!(run(&started, &[], 3)[0].1, "GR-1-01");
        let mut none = started.clone();
        none[0].available = false;
        none[1].available = false;
        assert!(run(&none, &[], 3).is_empty());
    }
}
