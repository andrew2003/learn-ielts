//! The grammar level check: which questions a learner gets and which level the answers give.
//! Pure: no database, no clock, no random numbers; every "random" order comes from a hash.

use std::collections::HashSet;

use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Questions asked at each level (levels 1 to 4).
pub const QUESTIONS_PER_LEVEL: usize = 2;
/// Right answers a level needs to count as passed.
pub const PASS_AT_LEVEL: usize = 2;
/// The highest level.
pub const TOP_LEVEL: u8 = 4;
/// The check is offered only with at least this many questions in all.
pub const MIN_QUESTIONS: usize = 4;

/// An exercise that may be asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub exercise_id: Uuid,
    pub topic_code: String,
    pub level: u8,
}

fn tie(user_id: Uuid, exercise_id: Uuid) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"grammar-placement");
    hasher.update(user_id.as_bytes());
    hasher.update(exercise_id.as_bytes());
    hasher.finalize().into()
}

/// The questions of the check, level 1 first: per level up to [`QUESTIONS_PER_LEVEL`], one per
/// topic first so that the questions spread over topics, then the rest.
pub fn pick_questions(candidates: &[Candidate], user_id: Uuid) -> Vec<Uuid> {
    let mut picked = Vec::new();
    for level in 1..=TOP_LEVEL {
        let mut here: Vec<&Candidate> = candidates
            .iter()
            .filter(|candidate| candidate.level == level)
            .collect();
        here.sort_by_key(|candidate| tie(user_id, candidate.exercise_id));
        let mut topics: HashSet<&str> = HashSet::new();
        let mut chosen: Vec<Uuid> = Vec::new();
        let mut rest: Vec<Uuid> = Vec::new();
        for candidate in here {
            if topics.insert(candidate.topic_code.as_str()) {
                chosen.push(candidate.exercise_id);
            } else {
                rest.push(candidate.exercise_id);
            }
        }
        chosen.extend(rest);
        chosen.truncate(QUESTIONS_PER_LEVEL);
        picked.extend(chosen);
    }
    picked
}

/// What the answers of one level came to: `(level, asked, right)`.
pub type LevelScore = (u8, usize, usize);

/// 1 plus the levels passed in a row from level 1, at most [`TOP_LEVEL`]. A level with no
/// question stops the count; a question left unanswered is simply not right.
pub fn level_of(scores: &[LevelScore]) -> u8 {
    let mut passed = 0u8;
    for level in 1..=TOP_LEVEL {
        let Some((_, asked, right)) = scores.iter().find(|score| score.0 == level) else {
            break;
        };
        if *asked == 0 || *right < PASS_AT_LEVEL.min(*asked) {
            break;
        }
        passed += 1;
    }
    (1 + passed).min(TOP_LEVEL)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(n: u128, topic: &str, level: u8) -> Candidate {
        Candidate {
            exercise_id: Uuid::from_u128(n),
            topic_code: topic.to_owned(),
            level,
        }
    }

    #[test]
    fn f08_r05_placement_level_of_is_pure() {
        let table: [(&[LevelScore], u8); 8] = [
            (&[], 1),
            (&[(1, 2, 0)], 1),
            (&[(1, 2, 2)], 2),
            (&[(1, 2, 2), (2, 2, 1)], 2),
            (&[(1, 2, 2), (2, 2, 2), (3, 2, 2), (4, 2, 2)], 4),
            (&[(1, 2, 2), (3, 2, 2)], 2),
            (&[(1, 2, 2), (2, 2, 2), (3, 2, 2)], 4),
            (&[(1, 1, 1), (2, 2, 2)], 3),
        ];
        for (scores, level) in table {
            assert_eq!(level_of(scores), level, "{scores:?}");
        }
    }

    #[test]
    fn f08_r05_two_per_level_spread_over_topics_and_stable() {
        let user = Uuid::from_u128(7);
        let mut pool = Vec::new();
        let mut n = 1;
        for level in 1..=4u8 {
            for topic in 0..3 {
                for _ in 0..3 {
                    pool.push(candidate(n, &format!("GR-{level}-0{topic}"), level));
                    n += 1;
                }
            }
        }
        let first = pick_questions(&pool, user);
        assert_eq!(first.len(), 8);
        assert_eq!(first, pick_questions(&pool, user));
        for level in 1..=4usize {
            let slice = &first[(level - 1) * 2..level * 2];
            let topics: HashSet<&str> = slice
                .iter()
                .map(|id| {
                    pool.iter()
                        .find(|c| c.exercise_id == *id)
                        .map_or("", |c| c.topic_code.as_str())
                })
                .collect();
            assert_eq!(topics.len(), 2, "level {level}");
        }
    }

    #[test]
    fn f08_r05_a_level_with_too_few_candidates_gives_what_there_is() {
        let pool = [candidate(1, "GR-1-01", 1), candidate(2, "GR-3-01", 3)];
        assert_eq!(pick_questions(&pool, Uuid::from_u128(1)).len(), 2);
    }
}
