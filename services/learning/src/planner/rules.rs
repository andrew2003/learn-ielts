//! The rules that choose and fit the items of a day. Table-driven by `shifts`; every step is a
//! small function so that a test can name it.

use std::collections::HashSet;

use uuid::Uuid;

use super::shifts::{
    LIGHT_ITEM_MINUTES, LIGHT_REVIEW_MINUTES, REVIEW_UNIT, SWAP_LISTENING_MINUTES, Shift, floor_of,
    shift_for,
};
use super::{ItemKey, Kind, MAX_ITEMS, Reason, SKILL_WINDOW_DAYS, is_error_code};
use crate::store::grammar_errors::REPEAT_COUNT;

/// Calendar days without study before today that make the day a light one.
pub const BREAK_DAYS: i64 = 3;
/// The skill M1 can plan.
pub const PLANNABLE_SKILL: &str = "listening";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrammarKind {
    NewLesson,
    Review,
    RepeatedError,
}

/// A grammar item of "Today": the planner decides which of them fit the day. `rank` is its place
/// in that list (smaller first), so that the order of the vector given in does not matter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrammarCandidate {
    pub kind: GrammarKind,
    pub rank: u32,
    pub topic_code: String,
    pub error_code: Option<String>,
    pub count: i64,
}

/// An open error pattern of the learner and how many counted errors it holds in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternCandidate {
    pub pattern_id: Uuid,
    pub error_code: Option<String>,
    pub count: i64,
}

/// An item put off yesterday that comes first today.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carry {
    pub kind: Kind,
    pub topic_code: Option<String>,
    pub pattern_id: Option<Uuid>,
    pub section_id: Option<Uuid>,
    pub error_code: Option<String>,
    pub minutes: u32,
    pub reason: Reason,
}

/// An item already in the session that a rebuild keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub key: ItemKey,
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanInput {
    /// The minutes of the day.
    pub minutes: u32,
    /// Days from the learner's last study before today to today; `None` for a learner with no
    /// study before today.
    pub days_since_active: Option<i64>,
    /// How many sessions the learner had before today.
    pub study_day_index: u32,
    pub weak_skill: Option<String>,
    /// Days since the last listening item the learner did; `None` when never.
    pub listening_days: Option<i64>,
    pub due_words: u32,
    pub grammar: Vec<GrammarCandidate>,
    pub patterns: Vec<PatternCandidate>,
    pub deferred: Vec<Carry>,
    /// A topic of the lowest level that the learner has not started, for the light session.
    pub easy_topic: Option<String>,
    /// Days to the exam. In M1 no item kind changes with it, so the planner does not read it.
    pub exam_in_days: Option<i64>,
    /// What a rebuild keeps: these keys and codes are not proposed again.
    pub taken: Vec<Taken>,
    /// The minutes of the items a rebuild keeps.
    pub reserved_minutes: u32,
    /// The part of `reserved_minutes` that is review: it counts against the review cap.
    pub reserved_review_minutes: u32,
    /// Whether a rebuild keeps the easy item of a light day.
    pub easy_item_kept: bool,
    /// How many more items the session can hold.
    pub free_slots: usize,
}

impl PlanInput {
    /// An input with nothing but the minutes of the day.
    pub fn new(minutes: u32) -> Self {
        Self {
            minutes,
            days_since_active: None,
            study_day_index: 0,
            weak_skill: None,
            listening_days: None,
            due_words: 0,
            grammar: Vec::new(),
            patterns: Vec::new(),
            deferred: Vec::new(),
            easy_topic: None,
            exam_in_days: None,
            taken: Vec::new(),
            reserved_minutes: 0,
            reserved_review_minutes: 0,
            easy_item_kept: false,
            free_slots: MAX_ITEMS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedItem {
    pub kind: Kind,
    pub topic_code: Option<String>,
    pub pattern_id: Option<Uuid>,
    pub section_id: Option<Uuid>,
    pub error_code: Option<String>,
    pub minutes: u32,
    pub reason: Reason,
}

impl PlannedItem {
    pub fn key(&self) -> ItemKey {
        ItemKey {
            kind: self.kind,
            topic_code: self.topic_code.clone(),
            pattern_id: self.pattern_id,
            section_id: self.section_id,
        }
    }

    fn of(kind: Kind, minutes: u32, reason: Reason) -> Self {
        Self {
            kind,
            topic_code: None,
            pattern_id: None,
            section_id: None,
            error_code: None,
            minutes,
            reason,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub items: Vec<PlannedItem>,
    pub light: bool,
}

/// The skill of the weak-skill block. Only listening has items in M1, so it is listening
/// whatever the profile says; this is the one place to change when Reading gets items.
pub fn weak_skill(_profile_skill: Option<&str>) -> &'static str {
    PLANNABLE_SKILL
}

/// The number of days the learner did not study before today, when that makes a light day.
pub fn break_days(days_since_active: Option<i64>) -> Option<i64> {
    let off = days_since_active? - 1;
    (off >= BREAK_DAYS).then_some(off)
}

/// What a day may keep: no key twice, no error code in two items.
struct Selection {
    keys: HashSet<ItemKey>,
    codes: HashSet<String>,
}

impl Selection {
    fn new(taken: &[Taken]) -> Self {
        Self {
            keys: taken.iter().map(|taken| taken.key.clone()).collect(),
            codes: taken
                .iter()
                .filter_map(|taken| taken.error_code.clone())
                .collect(),
        }
    }

    fn accepts(&self, item: &PlannedItem) -> bool {
        !self.keys.contains(&item.key())
            && item
                .error_code
                .as_ref()
                .is_none_or(|code| !self.codes.contains(code))
    }

    fn add(&mut self, item: PlannedItem, into: &mut Vec<PlannedItem>) -> bool {
        if !self.accepts(&item) {
            return false;
        }
        self.keys.insert(item.key());
        if let Some(code) = &item.error_code {
            self.codes.insert(code.clone());
        }
        into.push(item);
        true
    }

    fn reserve(&mut self, key: ItemKey, error_code: Option<&String>) {
        self.keys.insert(key);
        if let Some(code) = error_code {
            self.codes.insert(code.clone());
        }
    }
}

fn sorted_grammar(input: &PlanInput, kind: GrammarKind) -> Vec<&GrammarCandidate> {
    let mut found: Vec<&GrammarCandidate> = input
        .grammar
        .iter()
        .filter(|candidate| candidate.kind == kind)
        .collect();
    found.sort_by(|a, b| (a.rank, &a.topic_code).cmp(&(b.rank, &b.topic_code)));
    found
}

fn sorted_patterns(input: &PlanInput) -> Vec<&PatternCandidate> {
    let mut found: Vec<&PatternCandidate> = input
        .patterns
        .iter()
        .filter(|pattern| pattern.count >= REPEAT_COUNT)
        .collect();
    found.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.pattern_id.cmp(&b.pattern_id))
    });
    found
}

/// Review minutes still free: review of the whole day stays at most the shift's and at most a
/// third of the day, counting what the session already keeps, and at most what is due and not
/// yet in the session (5 minutes for the words and 5 for each grammar review). `used` is the
/// review the session already holds.
fn review_minutes(
    cap: u32,
    used: u32,
    input: &PlanInput,
    reviews: &[&GrammarCandidate],
    selection: &Selection,
) -> u32 {
    let words = if words_open(input, selection) {
        REVIEW_UNIT
    } else {
        0
    };
    let open = reviews
        .iter()
        .filter(|candidate| selection.accepts(&review_item(candidate, REVIEW_UNIT)))
        .count();
    let need = words + REVIEW_UNIT * u32::try_from(open).unwrap_or(MAX_ITEMS as u32);
    review_room(cap, used, input).min(need)
}

fn review_room(cap: u32, used: u32, input: &PlanInput) -> u32 {
    cap.min(input.minutes / 3).saturating_sub(used)
}

fn words_item(input: &PlanInput, minutes: u32) -> PlannedItem {
    let reason = Reason::review_due(i64::from(input.due_words), None);
    PlannedItem::of(Kind::VocabReview, minutes, reason)
}

fn words_open(input: &PlanInput, selection: &Selection) -> bool {
    input.due_words > 0 && selection.accepts(&words_item(input, REVIEW_UNIT))
}

fn review_item(candidate: &GrammarCandidate, minutes: u32) -> PlannedItem {
    let mut item = PlannedItem::of(
        Kind::GrammarReview,
        minutes,
        Reason::review_due(1, Some(candidate.topic_code.clone())),
    );
    item.topic_code = Some(candidate.topic_code.clone());
    item
}

fn review_items(
    minutes: u32,
    input: &PlanInput,
    reviews: &[&GrammarCandidate],
    selection: &mut Selection,
) -> Vec<PlannedItem> {
    let mut items = Vec::new();
    let mut left = minutes;
    if left > 0 && words_open(input, selection) {
        let given = left.min(REVIEW_UNIT);
        if selection.add(words_item(input, given), &mut items) {
            left -= given;
        }
    }
    for candidate in reviews {
        if left == 0 {
            break;
        }
        let given = left.min(REVIEW_UNIT);
        if selection.add(review_item(candidate, given), &mut items) {
            left -= given;
        }
    }
    items
}

fn lesson_item(candidate: &GrammarCandidate, minutes: u32) -> PlannedItem {
    let reason = match candidate.kind {
        GrammarKind::RepeatedError => Reason::repeated_error(
            candidate.count,
            candidate.error_code.clone(),
            Some(candidate.topic_code.clone()),
        ),
        _ => Reason::next_topic(&candidate.topic_code),
    };
    let mut item = PlannedItem::of(Kind::GrammarLesson, minutes, reason);
    item.topic_code = Some(candidate.topic_code.clone());
    item.error_code = candidate
        .error_code
        .clone()
        .filter(|code| is_error_code(code));
    item
}

fn carried(carry: &Carry) -> PlannedItem {
    PlannedItem {
        kind: carry.kind,
        topic_code: carry.topic_code.clone(),
        pattern_id: carry.pattern_id,
        section_id: carry.section_id,
        error_code: carry.error_code.clone(),
        minutes: carry.minutes,
        reason: carry.reason.clone(),
    }
}

fn listening_item(minutes: u32, reason: Reason) -> PlannedItem {
    PlannedItem::of(Kind::ListeningGuided, minutes, reason)
}

/// The day of a learner who is back after a break: a little review and one easy thing.
fn light_items(days_off: i64, input: &PlanInput, selection: &mut Selection) -> Vec<PlannedItem> {
    let reviews = sorted_grammar(input, GrammarKind::Review);
    let minutes = review_minutes(
        LIGHT_REVIEW_MINUTES,
        input.reserved_review_minutes,
        input,
        &reviews,
        selection,
    );
    let mut items = review_items(minutes, input, &reviews, selection);
    if input.easy_item_kept {
        return items;
    }
    let reason = Reason::light_after_break(days_off);
    let easy = match &input.easy_topic {
        Some(topic) => {
            let mut item = PlannedItem::of(Kind::GrammarLesson, LIGHT_ITEM_MINUTES, reason.clone());
            item.topic_code = Some(topic.clone());
            if selection.accepts(&item) {
                item
            } else {
                listening_item(LIGHT_ITEM_MINUTES, reason)
            }
        }
        None => listening_item(LIGHT_ITEM_MINUTES, reason),
    };
    selection.add(easy, &mut items);
    items
}

fn error_fix_item(shift: &Shift, input: &PlanInput, selection: &Selection) -> Option<PlannedItem> {
    if shift.error_fix == 0 {
        return None;
    }
    sorted_patterns(input).into_iter().find_map(|pattern| {
        let code = pattern
            .error_code
            .clone()
            .filter(|code| is_error_code(code));
        let mut item = PlannedItem::of(
            Kind::ErrorFix,
            shift.error_fix,
            Reason::repeated_error(pattern.count, code.clone(), None),
        );
        item.pattern_id = Some(pattern.pattern_id);
        item.error_code = code;
        selection.accepts(&item).then_some(item)
    })
}

fn normal_items(shift: &Shift, input: &PlanInput, selection: &mut Selection) -> Vec<PlannedItem> {
    let mut items: Vec<PlannedItem> = Vec::new();
    let mut carry: Vec<&Carry> = input.deferred.iter().collect();
    carry.sort_by(|a, b| {
        (a.kind, &a.topic_code, a.pattern_id, a.section_id).cmp(&(
            b.kind,
            &b.topic_code,
            b.pattern_id,
            b.section_id,
        ))
    });
    // A review put off yesterday still counts against the review cap; with no room left it is
    // not carried (the words or the topic are still due and come back through the queue).
    let mut review_used = input.reserved_review_minutes;
    for entry in carry {
        let mut item = carried(entry);
        if item.kind.is_review() {
            let room = review_room(shift.review, review_used, input);
            if room == 0 {
                continue;
            }
            item.minutes = item.minutes.min(room);
        }
        let review = item.kind.is_review().then_some(item.minutes);
        if selection.add(item, &mut items) {
            review_used += review.unwrap_or(0);
        }
    }

    let skill = weak_skill(input.weak_skill.as_deref());
    let not_seen = input
        .listening_days
        .is_none_or(|days| days >= SKILL_WINDOW_DAYS);
    let third_day = input.study_day_index % 3 == 2;
    let swap = shift.name == "10" && (third_day || not_seen);
    let (listening_minutes, grammar_minutes) = if swap {
        (SWAP_LISTENING_MINUTES, 0)
    } else {
        (shift.listening, shift.grammar)
    };
    let listening = (listening_minutes > 0).then(|| {
        let reason = if not_seen {
            Reason::skill_not_seen(skill, input.listening_days.unwrap_or(SKILL_WINDOW_DAYS))
        } else {
            Reason::weak_skill(skill)
        };
        listening_item(listening_minutes, reason)
    });
    if let Some(item) = listening.clone().filter(|_| not_seen) {
        selection.add(item, &mut items);
    }

    let reviews = sorted_grammar(input, GrammarKind::Review);
    let minutes = review_minutes(shift.review, review_used, input, &reviews, selection);
    items.extend(review_items(minutes, input, &reviews, selection));

    // The error log has the first claim on an error code, then vocabulary, then grammar.
    let fix = error_fix_item(shift, input, selection);
    if let Some(item) = &fix {
        selection.reserve(item.key(), item.error_code.as_ref());
    }

    if grammar_minutes > 0 {
        let candidates = sorted_grammar(input, GrammarKind::RepeatedError)
            .into_iter()
            .chain(sorted_grammar(input, GrammarKind::NewLesson));
        for candidate in candidates {
            if selection.add(lesson_item(candidate, grammar_minutes), &mut items) {
                break;
            }
        }
    }
    if let Some(item) = fix {
        items.push(item);
    }
    if let Some(item) = listening.filter(|_| !not_seen) {
        selection.add(item, &mut items);
    }
    items
}

/// Makes the items fit the minutes: first shorter items (a lesson not below 8 minutes), then
/// shorter review items, and only then the last item that is not a review goes.
pub fn fit(mut items: Vec<PlannedItem>, budget: u32) -> Vec<PlannedItem> {
    loop {
        let total: u32 = items.iter().map(|item| item.minutes).sum();
        if total <= budget {
            return items;
        }
        let mut excess = total - budget;
        for want_review in [false, true] {
            for item in items.iter_mut().rev() {
                if item.kind.is_review() != want_review || excess == 0 {
                    continue;
                }
                let cut = excess.min(item.minutes.saturating_sub(floor_of(item.kind)));
                item.minutes -= cut;
                excess -= cut;
            }
        }
        if excess == 0 {
            return items;
        }
        let last = items
            .iter()
            .rposition(|item| !item.kind.is_review())
            .or_else(|| items.len().checked_sub(1));
        match last {
            Some(index) => {
                items.remove(index);
            }
            None => return items,
        }
    }
}

/// The session of the day.
pub fn plan(input: &PlanInput) -> Plan {
    let budget = input.minutes.saturating_sub(input.reserved_minutes);
    let mut selection = Selection::new(&input.taken);
    let days_off = break_days(input.days_since_active);
    let items = match days_off {
        Some(days) => light_items(days, input, &mut selection),
        None => normal_items(shift_for(input.minutes), input, &mut selection),
    };
    let mut items = fit(items, budget);
    items.truncate(input.free_slots.min(MAX_ITEMS));
    Plan {
        items,
        light: days_off.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planner::REASON_CODES;

    fn uid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn lesson(kind: GrammarKind, rank: u32, topic: &str, code: Option<&str>) -> GrammarCandidate {
        GrammarCandidate {
            kind,
            rank,
            topic_code: topic.to_owned(),
            error_code: code.map(str::to_owned),
            count: 3,
        }
    }

    /// A learner who studied yesterday, heard listening yesterday, with words and grammar due.
    fn busy(minutes: u32) -> PlanInput {
        let mut input = PlanInput::new(minutes);
        input.days_since_active = Some(1);
        input.listening_days = Some(1);
        input.due_words = 12;
        input.grammar = vec![
            lesson(GrammarKind::RepeatedError, 0, "GR-2-04", Some("ART-01")),
            lesson(GrammarKind::Review, 1, "GR-1-01", None),
            lesson(GrammarKind::Review, 2, "GR-1-02", None),
            lesson(GrammarKind::NewLesson, 3, "GR-2-05", None),
        ];
        input.patterns = vec![PatternCandidate {
            pattern_id: uid(1),
            error_code: Some("ART-01".to_owned()),
            count: 6,
        }];
        input
    }

    fn shape(plan: &Plan) -> Vec<(&'static str, u32)> {
        plan.items
            .iter()
            .map(|item| (item.kind.as_str(), item.minutes))
            .collect()
    }

    #[test]
    fn f10_r02_shift_table_gives_the_listed_blocks_for_10_20_45_and_90_minutes() {
        assert_eq!(
            shape(&plan(&busy(15))),
            [("vocab_review", 5), ("grammar_lesson", 10)]
        );
        assert_eq!(
            shape(&plan(&busy(20))),
            [("vocab_review", 5), ("listening_guided", 15)]
        );
        assert_eq!(
            shape(&plan(&busy(45))),
            [
                ("vocab_review", 5),
                ("grammar_review", 5),
                ("grammar_lesson", 10),
                ("listening_guided", 25),
            ]
        );
        assert_eq!(
            shape(&plan(&busy(90))),
            [
                ("vocab_review", 5),
                ("grammar_review", 5),
                ("grammar_lesson", 10),
                ("error_fix", 15),
                ("listening_guided", 45),
            ]
        );
    }

    #[test]
    fn f10_r02_every_reason_names_what_the_learner_sees() {
        let found = plan(&busy(45));
        let reasons: Vec<&str> = found.items.iter().map(|item| item.reason.code).collect();
        assert_eq!(
            reasons,
            ["REVIEW_DUE", "REVIEW_DUE", "REPEATED_ERROR", "WEAK_SKILL"]
        );
        let lesson = &found.items[2];
        assert_eq!(lesson.reason.count, Some(3));
        assert_eq!(lesson.reason.days, Some(7));
        assert_eq!(lesson.reason.error_code.as_deref(), Some("ART-01"));
    }

    #[test]
    fn f10_r02_review_never_exceeds_one_third_and_never_exceeds_the_need() {
        let found = plan(&busy(10));
        let review: u32 = found
            .items
            .iter()
            .filter(|item| item.kind.is_review())
            .map(|item| item.minutes)
            .sum();
        assert_eq!(review, 2);
        let mut input = busy(90);
        input.due_words = 0;
        input
            .grammar
            .retain(|candidate| candidate.kind != GrammarKind::Review);
        assert!(plan(&input).items.iter().all(|item| !item.kind.is_review()));
        let mut one = busy(90);
        one.grammar.retain(|candidate| candidate.rank != 2);
        let review: u32 = plan(&one)
            .items
            .iter()
            .filter(|item| item.kind.is_review())
            .map(|item| item.minutes)
            .sum();
        assert_eq!(review, 10);
    }

    #[test]
    fn f10_r02_a_lesson_is_shortened_to_eight_minutes_and_then_a_review_gives_way() {
        let found = plan(&busy(10));
        assert_eq!(shape(&found), [("vocab_review", 2), ("grammar_lesson", 8)]);
        let tiny = plan(&busy(5));
        let total: u32 = tiny.items.iter().map(|item| item.minutes).sum();
        assert!(total <= 5);
    }

    #[test]
    fn f10_r02_every_item_once_and_one_error_code_one_item_with_error_log_first() {
        let found = plan(&busy(90));
        let lesson = found
            .items
            .iter()
            .find(|item| item.kind == Kind::GrammarLesson);
        // ART-01 belongs to the error-log item, so the grammar lesson is the next candidate.
        assert_eq!(
            lesson.and_then(|item| item.topic_code.as_deref()),
            Some("GR-2-05")
        );
        let fix = found.items.iter().find(|item| item.kind == Kind::ErrorFix);
        assert_eq!(fix.and_then(|item| item.pattern_id), Some(uid(1)));
        let mut keys: Vec<ItemKey> = found.items.iter().map(PlannedItem::key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), found.items.len());
        let mut doubled = busy(90);
        doubled.deferred = vec![Carry {
            kind: Kind::GrammarReview,
            topic_code: Some("GR-1-01".to_owned()),
            pattern_id: None,
            section_id: None,
            error_code: None,
            minutes: 5,
            reason: Reason::review_due(1, Some("GR-1-01".to_owned())),
        }];
        let found = plan(&doubled);
        let reviews = found
            .items
            .iter()
            .filter(|item| item.topic_code.as_deref() == Some("GR-1-01"))
            .count();
        assert_eq!(reviews, 1);
        assert_eq!(found.items[0].kind, Kind::GrammarReview);
    }

    #[test]
    fn f10_r06_a_skill_not_seen_for_six_days_goes_first() {
        let mut input = busy(45);
        input.listening_days = Some(6);
        let found = plan(&input);
        assert_eq!(found.items[0].kind, Kind::ListeningGuided);
        assert_eq!(found.items[0].reason.code, "SKILL_NOT_SEEN");
        assert_eq!(found.items[0].reason.days, Some(6));
        input.listening_days = Some(5);
        assert_eq!(plan(&input).items[0].kind, Kind::VocabReview);
        input.listening_days = None;
        assert_eq!(plan(&input).items[0].reason.code, "SKILL_NOT_SEEN");
    }

    #[test]
    fn f10_r05_every_third_study_day_swaps_grammar_for_listening_in_the_10_minute_shift() {
        let mut input = busy(15);
        input.study_day_index = 1;
        assert_eq!(plan(&input).items[1].kind, Kind::GrammarLesson);
        input.study_day_index = 2;
        let found = plan(&input);
        assert_eq!(
            shape(&found),
            [("vocab_review", 5), ("listening_guided", 10)]
        );
        input.study_day_index = 5;
        assert_eq!(plan(&input).items[1].kind, Kind::ListeningGuided);
        input.study_day_index = 3;
        assert_eq!(plan(&input).items[1].kind, Kind::GrammarLesson);
    }

    #[test]
    fn f10_r03_three_days_without_study_gives_a_light_session_and_a_new_learner_does_not() {
        let mut input = busy(45);
        input.easy_topic = Some("GR-1-03".to_owned());
        input.days_since_active = Some(4);
        let found = plan(&input);
        assert!(found.light);
        assert_eq!(
            shape(&found),
            [
                ("vocab_review", 5),
                ("grammar_review", 5),
                ("grammar_lesson", 10)
            ]
        );
        let last = &found.items[2];
        assert_eq!(last.topic_code.as_deref(), Some("GR-1-03"));
        assert_eq!(last.reason.code, "LIGHT_AFTER_BREAK");
        assert_eq!(last.reason.days, Some(3));
        input.easy_topic = None;
        assert_eq!(
            plan(&input).items.last().map(|i| i.kind),
            Some(Kind::ListeningGuided)
        );
        input.days_since_active = Some(3);
        assert!(!plan(&input).light);
        input.days_since_active = None;
        assert!(!plan(&input).light);
        let mut review: Vec<u32> = Vec::new();
        let mut long_break = busy(240);
        long_break.days_since_active = Some(30);
        for item in plan(&long_break).items {
            if item.kind.is_review() {
                review.push(item.minutes);
            }
        }
        assert!(review.iter().sum::<u32>() <= 10);
    }

    #[test]
    fn f10_r03_a_rebuild_of_a_light_day_adds_no_second_easy_item() {
        let mut input = PlanInput::new(45);
        input.days_since_active = Some(10);
        input.easy_topic = Some("GR-1-03".to_owned());
        let first = plan(&input);
        assert_eq!(shape(&first), [("grammar_lesson", 10)]);

        input.taken = vec![Taken {
            key: first.items[0].key(),
            error_code: None,
        }];
        input.reserved_minutes = 10;
        input.easy_item_kept = true;
        for topic in [Some("GR-1-03"), Some("GR-1-04"), None] {
            input.easy_topic = topic.map(str::to_owned);
            let rebuilt = plan(&input);
            assert!(rebuilt.light);
            assert_eq!(shape(&rebuilt), []);
        }

        input.due_words = 4;
        assert_eq!(shape(&plan(&input)), [("vocab_review", 5)]);

        // The easy item was removed: its key stays taken, but the day may have another one.
        input.due_words = 0;
        input.easy_item_kept = false;
        input.reserved_minutes = 0;
        input.easy_topic = Some("GR-1-03".to_owned());
        assert_eq!(shape(&plan(&input)), [("listening_guided", 10)]);
    }

    #[test]
    fn f10_r02_same_input_same_session() {
        let input = busy(90);
        let first = plan(&input);
        assert_eq!(first, plan(&input));
        let mut shuffled = input.clone();
        shuffled.grammar.reverse();
        shuffled.patterns.reverse();
        assert_eq!(first, plan(&shuffled));
        let mut two = busy(90);
        two.patterns.push(PatternCandidate {
            pattern_id: uid(0),
            error_code: None,
            count: 6,
        });
        let mut flipped = two.clone();
        flipped.patterns.reverse();
        assert_eq!(plan(&two), plan(&flipped));
    }

    #[test]
    fn f10_r02_a_rebuild_keeps_what_was_taken_and_fits_the_rest() {
        let mut input = busy(20);
        input.taken = vec![Taken {
            key: ItemKey {
                kind: Kind::VocabReview,
                topic_code: None,
                pattern_id: None,
                section_id: None,
            },
            error_code: None,
        }];
        input.reserved_minutes = 5;
        let found = plan(&input);
        assert!(
            found
                .items
                .iter()
                .all(|item| item.kind != Kind::VocabReview)
        );
        let total: u32 = found.items.iter().map(|item| item.minutes).sum();
        assert!(total <= 15);
        input.free_slots = 1;
        assert!(plan(&input).items.len() <= 1);
    }

    fn taken_review(topic: &str) -> Taken {
        Taken {
            key: ItemKey {
                kind: Kind::GrammarReview,
                topic_code: Some(topic.to_owned()),
                pattern_id: None,
                section_id: None,
            },
            error_code: None,
        }
    }

    fn review_of(plan: &Plan) -> u32 {
        plan.items
            .iter()
            .filter(|item| item.kind.is_review())
            .map(|item| item.minutes)
            .sum()
    }

    #[test]
    fn f10_r02_review_never_exceeds_one_third_after_a_rebuild() {
        let mut input = PlanInput::new(45);
        input.days_since_active = Some(1);
        input.listening_days = Some(1);
        for (rank, topic) in ["GR-1-01", "GR-1-02", "GR-1-03", "GR-1-04"]
            .into_iter()
            .enumerate()
        {
            input.grammar.push(lesson(
                GrammarKind::Review,
                u32::try_from(rank).unwrap(),
                topic,
                None,
            ));
        }
        let first = plan(&input);
        assert_eq!(review_of(&first), 10);

        input.taken = vec![taken_review("GR-1-01"), taken_review("GR-1-02")];
        input.reserved_minutes = 10;
        input.reserved_review_minutes = 10;
        input.free_slots = MAX_ITEMS - 2;
        let rebuilt = plan(&input);
        assert!(
            10 + review_of(&rebuilt) <= 45 / 3,
            "kept 10 and new {}",
            review_of(&rebuilt)
        );
        assert_eq!(review_of(&rebuilt), 0);

        input.minutes = 90;
        input.reserved_review_minutes = 5;
        let wider = plan(&input);
        assert_eq!(review_of(&wider), 5);
        let topics: Vec<&str> = wider
            .items
            .iter()
            .filter(|item| item.kind == Kind::GrammarReview)
            .filter_map(|item| item.topic_code.as_deref())
            .collect();
        assert_eq!(topics, ["GR-1-03"]);
    }

    #[test]
    fn f10_r02_a_kept_word_review_does_not_use_up_the_review_minutes() {
        let mut input = busy(90);
        input.grammar.retain(|candidate| candidate.rank != 2);
        input.taken = vec![Taken {
            key: ItemKey {
                kind: Kind::VocabReview,
                topic_code: None,
                pattern_id: None,
                section_id: None,
            },
            error_code: None,
        }];
        input.reserved_minutes = 5;
        input.reserved_review_minutes = 5;
        let found = plan(&input);
        let reviews: Vec<(&str, u32)> = found
            .items
            .iter()
            .filter(|item| item.kind.is_review())
            .map(|item| (item.kind.as_str(), item.minutes))
            .collect();
        assert_eq!(reviews, [("grammar_review", 5)]);
    }

    /// A small deterministic generator, so that a failure can be repeated.
    struct Dice(u64);

    impl Dice {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    fn generated(dice: &mut Dice) -> PlanInput {
        let mut input = PlanInput::new(u32::try_from(5 + dice.below(236)).unwrap());
        input.days_since_active = match dice.below(4) {
            0 => None,
            _ => Some(i64::try_from(dice.below(9)).unwrap()),
        };
        input.study_day_index = u32::try_from(dice.below(12)).unwrap();
        input.listening_days = match dice.below(3) {
            0 => None,
            _ => Some(i64::try_from(dice.below(10)).unwrap()),
        };
        input.due_words = u32::try_from(dice.below(30)).unwrap();
        let codes = ["ART-01", "SVA-01", "WOR-01", "CLA-01"];
        for index in 0..dice.below(7) {
            let kind = match dice.below(3) {
                0 => GrammarKind::NewLesson,
                1 => GrammarKind::Review,
                _ => GrammarKind::RepeatedError,
            };
            let code = codes[usize::try_from(dice.below(4)).unwrap()];
            input.grammar.push(GrammarCandidate {
                kind,
                rank: u32::try_from(index).unwrap(),
                topic_code: format!("GR-1-{:02}", dice.below(6)),
                error_code: (kind == GrammarKind::RepeatedError).then(|| code.to_owned()),
                count: i64::try_from(3 + dice.below(5)).unwrap(),
            });
        }
        for index in 0..dice.below(4) {
            input.patterns.push(PatternCandidate {
                pattern_id: uid(u128::from(index) + 1),
                error_code: (dice.below(2) == 0)
                    .then(|| codes[usize::try_from(dice.below(4)).unwrap()].to_owned()),
                count: i64::try_from(2 + dice.below(8)).unwrap(),
            });
        }
        if dice.below(3) == 0 {
            input.deferred.push(Carry {
                kind: Kind::GrammarLesson,
                topic_code: Some(format!("GR-1-{:02}", dice.below(6))),
                pattern_id: None,
                section_id: None,
                error_code: None,
                minutes: 10,
                reason: Reason::next_topic("GR-1-01"),
            });
        }
        if dice.below(3) == 0 {
            let topic = format!("GR-1-{:02}", dice.below(6));
            input.deferred.push(Carry {
                kind: Kind::GrammarReview,
                topic_code: Some(topic.clone()),
                pattern_id: None,
                section_id: None,
                error_code: None,
                minutes: REVIEW_UNIT,
                reason: Reason::review_due(1, Some(topic)),
            });
        }
        if dice.below(2) == 0 {
            input.easy_topic = Some("GR-1-09".to_owned());
        }
        if dice.below(3) == 0 {
            let reviews: Vec<String> = input
                .grammar
                .iter()
                .filter(|candidate| candidate.kind == GrammarKind::Review)
                .map(|candidate| candidate.topic_code.clone())
                .collect();
            for topic in reviews.iter().take(usize::try_from(dice.below(3)).unwrap()) {
                if input
                    .taken
                    .iter()
                    .all(|taken| taken.key.topic_code.as_ref() != Some(topic))
                {
                    input.taken.push(taken_review(topic));
                    input.reserved_review_minutes += REVIEW_UNIT;
                }
            }
            input.reserved_minutes = input.reserved_review_minutes;
            input.free_slots = MAX_ITEMS - input.taken.len();
        }
        input
    }

    #[test]
    fn f10_r02_every_generated_session_obeys_the_rules() {
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
        for case in 0..3000 {
            let input = generated(&mut dice);
            let found = plan(&input);
            let total: u32 = found.items.iter().map(|item| item.minutes).sum();
            assert!(
                total + input.reserved_minutes <= input.minutes.max(input.reserved_minutes),
                "case {case}: {total} > {}",
                input.minutes
            );
            let review = review_of(&found);
            let kept = input.reserved_review_minutes;
            assert!(
                review <= (input.minutes / 3).saturating_sub(kept),
                "case {case}: kept {kept}, new {review}, day {}",
                input.minutes
            );
            if found.light {
                assert!(
                    review <= LIGHT_REVIEW_MINUTES.saturating_sub(kept),
                    "case {case}"
                );
            }
            for taken in &input.taken {
                assert!(
                    found.items.iter().all(|item| item.key() != taken.key),
                    "case {case}: a kept item proposed again"
                );
            }
            let mut keys: Vec<ItemKey> = found.items.iter().map(PlannedItem::key).collect();
            keys.sort();
            let all = keys.len();
            keys.dedup();
            assert_eq!(keys.len(), all, "case {case}: an item twice");
            let mut codes: Vec<&String> = found
                .items
                .iter()
                .filter_map(|item| item.error_code.as_ref())
                .collect();
            codes.sort();
            let all = codes.len();
            codes.dedup();
            assert_eq!(codes.len(), all, "case {case}: an error code twice");
            assert!(found.items.len() <= MAX_ITEMS);
            for item in &found.items {
                assert!(REASON_CODES.contains(&item.reason.code), "case {case}");
                assert!(item.reason.is_complete(), "case {case}: {:?}", item.reason);
                assert!(item.minutes >= 1);
            }
            assert_eq!(found, plan(&input), "case {case}: not deterministic");
        }
    }
}
