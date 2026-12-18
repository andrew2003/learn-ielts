//! Which exercises a session asks, and the order in which a screen shows options and pieces.
//! Pure: no database, no clock, no random numbers; every "random" order comes from a hash.

use std::collections::HashMap;

use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use super::ExerciseKind;
use super::grade;

/// The order in which kinds are shown inside a session.
pub const KIND_ORDER: [ExerciseKind; 7] = [
    ExerciseKind::ChooseAnswer,
    ExerciseKind::FillBlank,
    ExerciseKind::VerbForm,
    ExerciseKind::FixError,
    ExerciseKind::Reorder,
    ExerciseKind::Combine,
    ExerciseKind::Rewrite,
];

/// An exercise that may be asked, with when this learner last answered it (counted answers only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    pub exercise_id: Uuid,
    pub kind: ExerciseKind,
    pub last_answered: Option<OffsetDateTime>,
}

fn rank(kind: ExerciseKind) -> usize {
    KIND_ORDER
        .iter()
        .position(|other| *other == kind)
        .unwrap_or(KIND_ORDER.len())
}

fn tie(session_id: Uuid, exercise_id: Uuid) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(session_id.as_bytes());
    hasher.update(exercise_id.as_bytes());
    hasher.finalize().into()
}

/// Up to `count` exercises: the ones never answered first, then the ones answered longest ago;
/// no kind takes more than its share while others are left; shown in the order of the kinds.
pub fn pick(session_id: Uuid, pool: &[Candidate], count: usize) -> Vec<Candidate> {
    let mut sorted: Vec<Candidate> = pool.to_vec();
    sorted.sort_by(|a, b| {
        a.last_answered
            .cmp(&b.last_answered)
            .then_with(|| tie(session_id, a.exercise_id).cmp(&tie(session_id, b.exercise_id)))
    });
    let kinds: usize = {
        let mut seen: Vec<ExerciseKind> = Vec::new();
        for candidate in &sorted {
            if !seen.contains(&candidate.kind) {
                seen.push(candidate.kind);
            }
        }
        seen.len().max(1)
    };
    let cap = count.div_ceil(kinds).max(2);
    let mut taken: Vec<Candidate> = Vec::new();
    let mut skipped: Vec<Candidate> = Vec::new();
    let mut per_kind: HashMap<ExerciseKind, usize> = HashMap::new();
    for candidate in sorted {
        if taken.len() >= count {
            break;
        }
        let used = per_kind.entry(candidate.kind).or_default();
        if *used >= cap {
            skipped.push(candidate);
        } else {
            *used += 1;
            taken.push(candidate);
        }
    }
    for candidate in skipped {
        if taken.len() >= count {
            break;
        }
        taken.push(candidate);
    }
    taken.sort_by_key(|candidate| rank(candidate.kind));
    taken
}

fn order_key(seed: &[u8], index: usize, item: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(seed);
    hasher.update(index.to_be_bytes());
    hasher.update(item.as_bytes());
    hasher.finalize().into()
}

/// The items in an order that depends only on the seed and the items.
pub fn shuffled(seed: &[u8], items: &[String]) -> Vec<String> {
    let mut keyed: Vec<([u8; 32], &String)> = items
        .iter()
        .enumerate()
        .map(|(index, item)| (order_key(seed, index, item), item))
        .collect();
    keyed.sort_by_key(|entry| entry.0);
    keyed.into_iter().map(|(_, item)| item.clone()).collect()
}

/// The seed of one exercise in one session.
pub fn seed(session_id: Uuid, exercise_id: Uuid) -> Vec<u8> {
    let mut seed = session_id.as_bytes().to_vec();
    seed.extend_from_slice(exercise_id.as_bytes());
    seed
}

/// The pieces of a `reorder` in a shuffled order that is none of the accepted sentences.
pub fn shuffled_pieces(seed: &[u8], pieces: &[String], accepted: &[String]) -> Vec<String> {
    let mut order = shuffled(seed, pieces);
    if order.len() < 2 {
        return order;
    }
    for _ in 0..order.len() {
        if !grade::matches(&order.join(" "), accepted) {
            break;
        }
        order.rotate_left(1);
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn candidate(n: u128, kind: ExerciseKind, age_days: Option<i64>) -> Candidate {
        let base = OffsetDateTime::UNIX_EPOCH + Duration::days(20_000);
        Candidate {
            exercise_id: id(n),
            kind,
            last_answered: age_days.map(|days| base - Duration::days(days)),
        }
    }

    fn ids(items: &[Candidate]) -> Vec<u128> {
        items.iter().map(|c| c.exercise_id.as_u128()).collect()
    }

    #[test]
    fn f08_r03_never_answered_come_first_then_the_oldest() {
        let pool = [
            candidate(1, ExerciseKind::ChooseAnswer, Some(1)),
            candidate(2, ExerciseKind::ChooseAnswer, Some(5)),
            candidate(3, ExerciseKind::ChooseAnswer, None),
            candidate(4, ExerciseKind::ChooseAnswer, Some(3)),
        ];
        let mut got = ids(&pick(id(99), &pool, 3));
        got.sort_unstable();
        assert_eq!(got, [2, 3, 4]);
    }

    #[test]
    fn f08_r03_a_kind_is_capped_while_others_are_left() {
        let mut pool = Vec::new();
        for n in 1..=8 {
            pool.push(candidate(n, ExerciseKind::ChooseAnswer, None));
        }
        pool.push(candidate(20, ExerciseKind::FixError, Some(9)));
        pool.push(candidate(21, ExerciseKind::Rewrite, Some(9)));
        pool.push(candidate(22, ExerciseKind::Reorder, Some(9)));
        // three kinds are not enough to fill 8 under the cap, so the cap relaxes
        let picked = pick(id(1), &pool, 8);
        assert_eq!(picked.len(), 8);
        // with 4 kinds the cap is 2 per kind first
        let pool = [
            candidate(1, ExerciseKind::ChooseAnswer, None),
            candidate(2, ExerciseKind::ChooseAnswer, None),
            candidate(3, ExerciseKind::ChooseAnswer, None),
            candidate(4, ExerciseKind::FixError, Some(5)),
            candidate(5, ExerciseKind::Rewrite, Some(5)),
            candidate(6, ExerciseKind::Reorder, Some(5)),
        ];
        let picked = pick(id(1), &pool, 4);
        let choose = picked
            .iter()
            .filter(|c| c.kind == ExerciseKind::ChooseAnswer)
            .count();
        assert_eq!(choose, 2);
        assert_eq!(picked.len(), 4);
    }

    #[test]
    fn f08_r03_the_final_order_follows_the_kinds() {
        let pool = [
            candidate(1, ExerciseKind::Rewrite, None),
            candidate(2, ExerciseKind::Combine, None),
            candidate(3, ExerciseKind::ChooseAnswer, None),
            candidate(4, ExerciseKind::Reorder, None),
            candidate(5, ExerciseKind::FixError, None),
            candidate(6, ExerciseKind::FillBlank, None),
            candidate(7, ExerciseKind::VerbForm, None),
        ];
        let kinds: Vec<ExerciseKind> = pick(id(1), &pool, 7).iter().map(|c| c.kind).collect();
        assert_eq!(kinds, KIND_ORDER);
    }

    #[test]
    fn f08_r03_a_small_pool_gives_all_of_it_and_the_same_pick_every_time() {
        let pool = [
            candidate(1, ExerciseKind::ChooseAnswer, Some(2)),
            candidate(2, ExerciseKind::FillBlank, Some(1)),
        ];
        assert_eq!(pick(id(1), &pool, 8).len(), 2);
        assert_eq!(pick(id(1), &pool, 8), pick(id(1), &pool, 8));
        assert!(pick(id(1), &[], 8).is_empty());
    }

    #[test]
    fn f08_r01_shuffles_depend_on_the_seed_only() {
        let items: Vec<String> = ["a", "b", "c", "d", "e"].map(str::to_owned).to_vec();
        let one = seed(id(1), id(2));
        assert_eq!(shuffled(&one, &items), shuffled(&one, &items));
        let mut orders = std::collections::HashSet::new();
        for n in 0..20 {
            orders.insert(shuffled(&seed(id(n), id(2)), &items));
        }
        assert!(orders.len() > 3);
        let mut back = shuffled(&one, &items);
        back.sort();
        assert_eq!(back, items);
    }

    #[test]
    fn f08_r01_shuffled_pieces_are_never_an_accepted_order() {
        let pieces: Vec<String> = ["the water", "is", "cold"].map(str::to_owned).to_vec();
        let accepted: Vec<String> = ["the water is cold", "is the water cold"]
            .map(str::to_owned)
            .to_vec();
        for n in 0..200 {
            let order = shuffled_pieces(&seed(id(n), id(7)), &pieces, &accepted);
            assert!(!grade::matches(&order.join(" "), &accepted), "{order:?}");
            let mut sorted = order.clone();
            sorted.sort();
            let mut expected = pieces.clone();
            expected.sort();
            assert_eq!(sorted, expected);
        }
    }
}
