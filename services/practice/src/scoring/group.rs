//! "In either order" groups: the answers of the group are one pool, and a repeated answer counts
//! once.

/// Which questions of a group are right. `items` are the comparable answers of the whole group
/// in question order, each with the position (in question order) of the question that held it;
/// `set` is the comparable accepted set. A repeat of an answer is dropped (the first one stays);
/// each distinct answer that is in the set is one point, given to the question that held it. An
/// answer that finds its question already credited (a list on one question) goes to the first
/// question that has no credit yet. The points never exceed `questions`.
pub fn credit(items: &[(usize, String)], set: &[String], questions: usize) -> Vec<bool> {
    let mut seen: Vec<&String> = Vec::new();
    let mut matched: Vec<usize> = Vec::new();
    for (source, item) in items {
        if seen.contains(&item) {
            continue;
        }
        seen.push(item);
        if set.contains(item) {
            matched.push(*source);
        }
    }
    let mut credited = vec![false; questions];
    let mut spare = 0;
    for source in matched {
        match credited.get_mut(source).filter(|slot| !**slot) {
            Some(slot) => *slot = true,
            None => spare += 1,
        }
    }
    for slot in credited.iter_mut().filter(|slot| !**slot).take(spare) {
        *slot = true;
    }
    credited
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(texts: &[(usize, &str)]) -> Vec<(usize, String)> {
        texts
            .iter()
            .map(|(source, text)| (*source, (*text).to_owned()))
            .collect()
    }

    fn set(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    #[test]
    fn a_swapped_pair_is_two_points_and_a_repeat_is_one() {
        let accepted = set(&["north", "south"]);
        assert_eq!(
            credit(&items(&[(0, "south"), (1, "north")]), &accepted, 2),
            [true, true]
        );
        assert_eq!(
            credit(&items(&[(0, "north"), (1, "north")]), &accepted, 2),
            [true, false]
        );
        assert_eq!(
            credit(&items(&[(0, "east"), (1, "south")]), &accepted, 2),
            [false, true]
        );
        assert_eq!(credit(&[], &accepted, 2), [false, false]);
    }

    #[test]
    fn a_list_on_one_question_credits_the_next_questions() {
        let accepted = set(&["a", "c"]);
        assert_eq!(
            credit(&items(&[(0, "c"), (0, "a")]), &accepted, 2),
            [true, true]
        );
        assert_eq!(
            credit(&items(&[(0, "a"), (0, "a")]), &accepted, 2),
            [true, false]
        );
    }

    #[test]
    fn points_never_exceed_the_questions() {
        let accepted = set(&["a", "b", "c"]);
        let found = credit(&items(&[(0, "a"), (0, "b"), (0, "c")]), &accepted, 2);
        assert_eq!(found, [true, true]);
    }
}
