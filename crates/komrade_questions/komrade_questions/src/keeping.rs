//! What waits to be kept, and for how long an answer waits for that.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use komrade_kernel::QuestionId;

use crate::kept::QuestionStoreError;

/// Whether what agents ask and what I decide now is kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Keeping {
    #[default]
    Kept,
    /// It reaches its agent all the same, and is gone when the daemon stops, unless it is kept again before that.
    NotKept { reason: String },
}

/// What the store does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Store {
    Free,
    Saves {
        id: QuestionId,
        since: Duration,
    },
    /// It failed, and is asked again then.
    Pauses {
        until: Duration,
    },
}

/// How long the store is left alone after a save that failed: twice as long after each next one.
const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// Which questions have to be saved, one at a time, and which answers wait for that. Every moment is one of
/// [`Now::awake`](crate::Now::awake).
#[derive(Debug, Clone)]
pub(crate) struct Keeper {
    /// How long an answer waits at most.
    within: Duration,
    /// Each is saved as it is by then. The first is saved first.
    waiting: VecDeque<QuestionId>,
    /// The answers that no agent is given yet, with since when.
    held_back: BTreeMap<QuestionId, Duration>,
    store: Store,
    keeping: Keeping,
    pause: Duration,
}

/// What changed for whoever is outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Changed {
    Nothing,
    /// What is decided is kept again, or not any more.
    Keeping,
}

impl Keeper {
    pub(crate) fn new(within: Duration) -> Self {
        Self {
            within,
            waiting: VecDeque::new(),
            held_back: BTreeMap::new(),
            store: Store::Free,
            keeping: Keeping::Kept,
            pause: FIRST_PAUSE,
        }
    }

    pub(crate) fn keeping(&self) -> &Keeping {
        &self.keeping
    }

    /// How many wait to be saved, the one that is being saved among them.
    pub(crate) fn unsaved(&self) -> usize {
        self.waiting.len() + usize::from(self.is_saving())
    }

    pub(crate) fn is_saving(&self) -> bool {
        matches!(self.store, Store::Saves { .. })
    }

    /// Whether `id` is another one now than what is kept of it.
    pub(crate) fn is_unsaved(&self, id: &QuestionId) -> bool {
        self.waiting.contains(id)
            || matches!(&self.store, Store::Saves { id: saved, .. } if saved == id)
    }

    /// Whether the answer to `id` is given to nobody yet.
    pub(crate) fn holds_back(&self, id: &QuestionId) -> bool {
        self.held_back.contains_key(id)
    }

    /// Has `id` saved.
    pub(crate) fn save(&mut self, id: &QuestionId) {
        if !self.waiting.contains(id) {
            self.waiting.push_back(id.clone());
        }
    }

    /// Has the answer to `id` saved before anybody is given it. While nothing is kept it waits for nothing.
    pub(crate) fn hold_back(&mut self, id: &QuestionId, awake: Duration) {
        self.save(id);
        if self.keeping == Keeping::Kept {
            self.held_back.insert(id.clone(), awake);
        }
    }

    /// The question to save now. The store does one thing at a time.
    pub(crate) fn next(&mut self, awake: Duration) -> Option<QuestionId> {
        if self.store != Store::Free {
            return None;
        }
        let id = self.waiting.pop_front()?;
        self.store = Store::Saves {
            id: id.clone(),
            since: awake,
        };
        Some(id)
    }

    pub(crate) fn saved(&mut self) -> Changed {
        let Store::Saves { id, .. } = std::mem::replace(&mut self.store, Store::Free) else {
            return Changed::Nothing;
        };
        // One that waits again was answered or ended since this save began.
        if !self.waiting.contains(&id) {
            self.held_back.remove(&id);
        }
        self.pause = FIRST_PAUSE;
        if self.keeping == Keeping::Kept || !self.waiting.is_empty() {
            return Changed::Nothing;
        }
        self.keeping = Keeping::Kept;
        Changed::Keeping
    }

    /// Returns for how long the store is left alone. What was to be saved is saved after the others, so one that can
    /// never be saved holds up no other.
    pub(crate) fn failed(
        &mut self,
        error: &QuestionStoreError,
        awake: Duration,
    ) -> (Changed, Duration) {
        let pause = self.pause;
        let until = awake + pause;
        if let Store::Saves { id, .. } = std::mem::replace(&mut self.store, Store::Pauses { until })
        {
            self.save(&id);
        }
        self.pause = LONGEST_PAUSE.min(pause * 2);
        (self.is_not_kept(&error.reason), pause)
    }

    /// Time passed: the store is asked again after its pause, and one that says nothing for too long holds back no
    /// answer.
    pub(crate) fn woke(&mut self, awake: Duration) -> Changed {
        let since = match &self.store {
            Store::Free => None,
            Store::Saves { since, .. } => Some(*since),
            Store::Pauses { until } => {
                if awake >= *until {
                    self.store = Store::Free;
                }
                None
            }
        };
        let mut waits = self.held_back.values().copied().chain(since);
        if waits.any(|since| awake.saturating_sub(since) >= self.within) {
            let within = self.within.as_secs();
            return self.is_not_kept(&format!("the archive takes longer than {within} seconds"));
        }
        Changed::Nothing
    }

    /// The daemon stops, so the store is asked again now.
    pub(crate) fn stops(&mut self) {
        if matches!(self.store, Store::Pauses { .. }) {
            self.store = Store::Free;
        }
    }

    fn is_not_kept(&mut self, reason: &str) -> Changed {
        self.held_back.clear();
        if self.keeping != Keeping::Kept {
            return Changed::Nothing;
        }
        self.keeping = Keeping::NotKept {
            reason: reason.to_owned(),
        };
        Changed::Keeping
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WITHIN: Duration = Duration::from_secs(2);

    fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn id(character: char) -> QuestionId {
        let characters = character.to_string().repeat(QuestionId::LENGTH);
        QuestionId::new(&format!("q-{characters}")).unwrap()
    }

    fn full() -> QuestionStoreError {
        QuestionStoreError {
            reason: "the disk is full".to_owned(),
        }
    }

    fn not_kept(keeper: &Keeper) -> Option<&str> {
        match keeper.keeping() {
            Keeping::Kept => None,
            Keeping::NotKept { reason } => Some(reason),
        }
    }

    #[test]
    fn one_question_is_saved_at_a_time_and_an_answer_waits_for_its_own() {
        let mut keeper = Keeper::new(WITHIN);
        keeper.hold_back(&id('a'), seconds(0));
        keeper.hold_back(&id('b'), seconds(0));

        assert_eq!(keeper.next(seconds(0)), Some(id('a')));
        assert_eq!(keeper.next(seconds(0)), None);
        assert_eq!(keeper.saved(), Changed::Nothing);
        assert_eq!(
            (keeper.holds_back(&id('a')), keeper.holds_back(&id('b'))),
            (false, true)
        );
        assert_eq!(keeper.next(seconds(1)), Some(id('b')));
        keeper.saved();
        assert_eq!((keeper.holds_back(&id('b')), keeper.unsaved()), (false, 0));
    }

    #[test]
    fn what_changes_while_it_is_saved_is_saved_again_and_still_waits() {
        let mut keeper = Keeper::new(WITHIN);
        keeper.hold_back(&id('a'), seconds(0));
        keeper.next(seconds(0));
        keeper.hold_back(&id('a'), seconds(1));

        keeper.saved();

        assert!(keeper.holds_back(&id('a')) && keeper.is_unsaved(&id('a')));
        assert_eq!(keeper.next(seconds(1)), Some(id('a')));
        keeper.saved();
        assert!(!keeper.holds_back(&id('a')) && !keeper.is_unsaved(&id('a')));
    }

    #[test]
    fn a_store_that_fails_holds_back_no_answer_and_is_asked_again_after_a_pause() {
        let mut keeper = Keeper::new(WITHIN);
        keeper.hold_back(&id('a'), seconds(0));
        keeper.hold_back(&id('b'), seconds(0));
        keeper.next(seconds(0));

        assert_eq!(
            keeper.failed(&full(), seconds(0)),
            (Changed::Keeping, FIRST_PAUSE)
        );

        assert_eq!(not_kept(&keeper), Some("the disk is full"));
        assert!(!keeper.holds_back(&id('a')) && !keeper.holds_back(&id('b')));
        keeper.hold_back(&id('c'), seconds(0));
        assert!(!keeper.holds_back(&id('c')), "it would wait for nothing");
        keeper.woke(Duration::from_millis(999));
        assert_eq!(keeper.next(seconds(1)), None);

        // The one that failed comes after those that waited, and what was missed is kept once all of it is.
        keeper.woke(seconds(1));
        for (next, changed) in [
            ('b', Changed::Nothing),
            ('a', Changed::Nothing),
            ('c', Changed::Keeping),
        ] {
            assert_eq!(keeper.next(seconds(1)), Some(id(next)));
            assert_eq!(keeper.saved(), changed);
        }
        assert_eq!(not_kept(&keeper), None);
    }

    #[test]
    fn each_failure_leaves_the_store_alone_for_twice_as_long() {
        let mut keeper = Keeper::new(WITHIN);
        keeper.save(&id('a'));
        let mut pauses = Vec::new();
        for hour in 0..8 {
            keeper.woke(seconds(hour * 3_600));
            assert_eq!(keeper.next(seconds(hour * 3_600)), Some(id('a')));
            let (_, pause) = keeper.failed(&full(), seconds(hour * 3_600));
            pauses.push(pause.as_secs());
        }
        assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 60, 60]);
    }

    #[test]
    fn a_store_that_says_nothing_holds_back_no_answer_for_long() {
        for behind_another in [vec![], vec!['b']] {
            let mut keeper = Keeper::new(WITHIN);
            for other in behind_another {
                keeper.save(&id(other));
                keeper.next(seconds(0));
            }
            keeper.hold_back(&id('a'), seconds(1));
            keeper.next(seconds(1));

            keeper.woke(Duration::from_millis(1_999));
            assert!(keeper.holds_back(&id('a')));
            keeper.woke(seconds(3));
            assert!(!keeper.holds_back(&id('a')));
            assert_eq!(
                not_kept(&keeper),
                Some("the archive takes longer than 2 seconds")
            );

            // It was only slow.
            while keeper.is_saving() {
                keeper.saved();
                keeper.next(seconds(4));
            }
            assert_eq!(not_kept(&keeper), None);
        }
    }

    #[test]
    fn a_daemon_that_stops_asks_a_store_that_failed_once_more() {
        let mut keeper = Keeper::new(WITHIN);
        keeper.save(&id('a'));
        keeper.next(seconds(0));
        keeper.failed(&full(), seconds(0));
        assert_eq!((keeper.is_saving(), keeper.unsaved()), (false, 1));

        keeper.stops();

        assert_eq!(keeper.next(seconds(0)), Some(id('a')));
        assert!(keeper.is_saving());
    }
}
