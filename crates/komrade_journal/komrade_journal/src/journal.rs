//! The journal itself: it numbers what happened, holds the last entries, and says what to keep and when.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::num::NonZeroUsize;

use chrono::TimeDelta;
use komrade_kernel::{EntryId, ForgeHost, JournalId};

use crate::budget::Answers;
use crate::{
    Actor, Budget, Cut, Entry, EntryNumber, Happened, JournalStoreError, Keep, KeptEntry,
    KeptJournal, Kind, READ_AT_ONCE, ReadAfterError, Reading, Refusal, Timestamp,
};

/// What a journal is configured with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JournalConfig {
    /// `journal.tail`. Default: 2,000 entries.
    pub tail: TailLimit,
    pub keep: Keep,
}

/// How many entries a journal holds: 1 to [`MOST`](Self::MOST).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TailLimit(NonZeroUsize);

/// What can be wrong with a [`TailLimit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TailLimitError {
    #[error("a journal holds one entry at least")]
    Zero,
    #[error("a journal holds {most} entries at most, and not {entries}")]
    TooMany { entries: usize, most: usize },
}

impl TailLimit {
    /// All that are held go to a follower in one message, of which a client reads 16 MiB: at some 350 bytes for an entry
    /// these are 7 MB.
    pub const MOST: usize = 20_000;

    pub const fn new(entries: usize) -> Result<Self, TailLimitError> {
        match NonZeroUsize::new(entries) {
            None => Err(TailLimitError::Zero),
            Some(_) if entries > Self::MOST => Err(TailLimitError::TooMany {
                entries,
                most: Self::MOST,
            }),
            Some(entries) => Ok(Self(entries)),
        }
    }

    pub const fn get(self) -> usize {
        self.0.get()
    }
}

impl Default for TailLimit {
    fn default() -> Self {
        const DEFAULT: NonZeroUsize = NonZeroUsize::new(2_000).unwrap();
        Self(DEFAULT)
    }
}

impl fmt::Display for TailLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What a journal is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// The daemon started, which is the first entry of each run.
    Started,
    Happened(Box<Happened>),
    /// Every entry of the last [`Output::Save`] is kept.
    Saved,
    /// None of them is known to be kept.
    SaveFailed(JournalStoreError),
    /// The last [`Output::Cut`] is through.
    CutDone(Cut),
    CutFailed,
    /// The time of the last [`Output::WakeIn`] is over.
    TimePassed,
    /// The daemon stops: what waits is saved once more, and then the journal has [`Output::Stopped`].
    Stop,
}

/// What a journal wants done.
///
/// At most one [`Save`](Self::Save), [`Cut`](Self::Cut) or [`WakeIn`](Self::WakeIn) is not answered at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// The entry is in the tail, and whoever follows hears of it.
    Publish(Box<Entry>),
    /// This is left at a forge from now on, as the entry that was published before it says, and whoever follows hears of
    /// it.
    Budget(Budget),
    /// The forge answers nothing until then, as the entry that was published before it says, and whoever follows hears of it.
    Refuses(Refusal),
    /// The forge answers again after it refused, and whoever follows hears of it.
    AnswersAgain(ForgeHost),
    /// The journal is or is not kept from now on, and whoever follows hears of it.
    Keeping(Keeping),
    /// Append these, all or none, to the journal with this [ID](Journal::id).
    Save(Vec<Entry>),
    Cut {
        keep: Keep,
        now: Timestamp,
    },
    /// Say [`Input::TimePassed`] after this time.
    WakeIn(TimeDelta),
    /// Nothing more is saved of what happened before [`Input::Stop`], of which so many entries are [lost](Journal::unsaved).
    Stopped {
        lost: u64,
    },
}

/// Whether what happens now is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Keeping {
    Kept,
    /// It is shown all the same, and is gone when the daemon stops, unless it is kept again before that.
    NotKept {
        reason: String,
    },
}

/// What the store does for the journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Store {
    Free,
    /// It appends every entry up to this one.
    Saves {
        through: EntryNumber,
    },
    Cuts,
    /// It failed, and is tried again once the time is over.
    Pauses,
    /// Nothing more is saved in this run: the store refuses what comes.
    Absent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Runs {
    On,
    Stopping,
}

/// How long the store is left alone after a save that failed: twice as long after each next one.
const FIRST_PAUSE: TimeDelta = TimeDelta::seconds(1);
const LONGEST_PAUSE: TimeDelta = TimeDelta::minutes(1);

/// After how many saved entries the journal looks again whether some have to go.
const CUT_EVERY: usize = 100;

/// What happened on the machine of a daemon, of which the last entries are held.
///
/// An entry gets its number and its moment at once, and is shown once it is kept, so that nobody was shown one that a
/// daemon which starts again does not have. While the store fails entries are shown all the same, and
/// [`Keeping::NotKept`] says so. What waits for the store waits in what is held here, and nowhere else.
#[ddd::aggregate]
#[derive(Debug, Clone)]
pub struct Journal {
    config: JournalConfig,
    id: JournalId,
    /// The number of the first entry of this run.
    started: EntryNumber,
    next: EntryNumber,
    /// The moment of the last entry of the run before, when it is known.
    before: Option<Timestamp>,
    /// Those that are shown, and after them those that wait to be.
    held: VecDeque<Entry>,
    /// Every entry up to this one is kept, or was never handed to the store and never will be.
    kept: Option<EntryNumber>,
    /// Every entry up to this one is shown.
    shown: Option<EntryNumber>,
    /// What each forge said last of those entries that are or were shown in this run, or are in the tail of the run before.
    budgets: BTreeMap<ForgeHost, Budget>,
    /// Those of the same entries that no answer came after. One whose moment is over stays until then.
    refusals: BTreeMap<ForgeHost, Refusal>,
    store: Store,
    keeping: Keeping,
    pause: TimeDelta,
    /// How many entries were saved since the last cut. `None` when one is due.
    saved_since_cut: Option<usize>,
    runs: Runs,
}

impl Journal {
    /// The first run of a journal, of which nothing is kept yet.
    pub fn new(config: JournalConfig, id: JournalId) -> Self {
        Self {
            config,
            id,
            started: EntryNumber::FIRST,
            next: EntryNumber::FIRST,
            before: None,
            held: VecDeque::new(),
            kept: None,
            shown: None,
            budgets: BTreeMap::new(),
            refusals: BTreeMap::new(),
            store: Store::Free,
            keeping: Keeping::Kept,
            pause: FIRST_PAUSE,
            saved_since_cut: None,
            runs: Runs::On,
        }
    }

    /// The next run of the journal that is kept as `kept`. An entry of it that cannot be read is left out.
    pub fn after(config: JournalConfig, kept: KeptJournal) -> Self {
        let KeptJournal { id, span, tail } = kept;
        let before = tail.last().and_then(KeptEntry::at);
        let readable = tail.into_iter().filter_map(|entry| match entry {
            KeptEntry::Entry(entry) => Some(*entry),
            KeptEntry::Unreadable { .. } => None,
        });
        let held: VecDeque<Entry> = readable.collect();
        let said = held.iter().filter_map(Budget::said_by);
        let mut refusals = BTreeMap::new();
        for answers in held.iter().filter_map(Answers::said_by) {
            take_in(&mut refusals, answers);
        }
        Self {
            refusals,
            started: span.newest.next(),
            next: span.newest.next(),
            before,
            budgets: said.map(|it| (it.host.clone(), it)).collect(),
            held,
            kept: Some(span.newest),
            shown: Some(span.newest),
            ..Self::new(config, id)
        }
    }

    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Output> {
        match input {
            Input::Started => {
                let last_entry_at = self.before;
                let kind = Kind::DaemonStarted { last_entry_at };
                self.enter(
                    Happened {
                        actor: Some(Actor::Daemon),
                        subject: None,
                        kind,
                    },
                    now,
                )
            }
            Input::Happened(happened) => self.enter(*happened, now),
            Input::Saved => self.saved(now),
            Input::SaveFailed(error) => self.save_failed(&error),
            Input::CutDone(cut) => {
                self.saved_since_cut = match cut {
                    Cut::Done => Some(0),
                    Cut::MoreMayGo => None,
                };
                self.cut_ended(now)
            }
            Input::CutFailed => {
                self.saved_since_cut = Some(0);
                self.cut_ended(now)
            }
            Input::TimePassed => {
                if self.store != Store::Pauses {
                    return vec![];
                }
                self.store = Store::Free;
                self.save().into_iter().collect()
            }
            Input::Stop => {
                self.runs = Runs::Stopping;
                match self.store {
                    Store::Saves { .. } | Store::Cuts => return vec![],
                    Store::Pauses => self.store = Store::Free,
                    Store::Free | Store::Absent => {}
                }
                vec![self.save().unwrap_or_else(|| self.stopped())]
            }
        }
    }

    fn enter(&mut self, happened: Happened, now: Timestamp) -> Vec<Output> {
        let number = self.next;
        self.next = number.next();
        self.held.push_back(Entry {
            number,
            at: now,
            happened,
        });
        let mut outputs = match self.keeping {
            Keeping::Kept => vec![],
            Keeping::NotKept { .. } => self.show_through(number),
        };
        outputs.extend(self.save());
        self.let_go();
        outputs
    }

    /// Has everything that waits saved, when the store is free.
    fn save(&mut self) -> Option<Output> {
        if self.store != Store::Free {
            return None;
        }
        let waiting = self.held.iter().filter(|it| Some(it.number) > self.kept);
        let waiting: Vec<Entry> = waiting.cloned().collect();
        let through = waiting.last()?.number;
        self.store = Store::Saves { through };
        Some(Output::Save(waiting))
    }

    fn cut(&mut self, now: Timestamp) -> Option<Output> {
        let is_due = self.saved_since_cut.is_none_or(|saved| saved >= CUT_EVERY);
        if self.store != Store::Free || !is_due {
            return None;
        }
        self.store = Store::Cuts;
        let keep = self.config.keep;
        Some(Output::Cut { keep, now })
    }

    fn saved(&mut self, now: Timestamp) -> Vec<Output> {
        let Store::Saves { through } = self.store else {
            return vec![];
        };
        let before = self.kept.replace(through);
        let is_new = |it: &&Entry| Some(it.number) > before && it.number <= through;
        let saved = self.held.iter().filter(is_new).count();
        self.saved_since_cut = self.saved_since_cut.map(|already| already + saved);
        self.pause = FIRST_PAUSE;
        self.store = Store::Free;
        let mut outputs = self.show_through(through);
        outputs.extend(self.kept_again());
        self.let_go();
        // A cut takes its turn between two saves, so entries that never stop coming do not put it off.
        let next = match self.runs {
            Runs::On => self.cut(now).or_else(|| self.save()),
            Runs::Stopping => self.save().or_else(|| Some(self.stopped())),
        };
        outputs.extend(next);
        outputs
    }

    /// Says that the journal is kept again, once nothing that was shown waits for the store.
    fn kept_again(&mut self) -> Option<Output> {
        let is_shown_and_waits =
            |it: &Entry| Some(it.number) > self.kept && Some(it.number) <= self.shown;
        if self.keeping == Keeping::Kept || self.held.iter().any(is_shown_and_waits) {
            return None;
        }
        self.keeping = Keeping::Kept;
        Some(Output::Keeping(Keeping::Kept))
    }

    /// Only a store that is unavailable is tried again, before anything is cut: it says the same of anything else. An
    /// entry that can never be kept is left out, so that the others are.
    fn save_failed(&mut self, error: &JournalStoreError) -> Vec<Output> {
        if !matches!(self.store, Store::Saves { .. }) {
            return vec![];
        }
        self.store = match error {
            JournalStoreError::NotWritable { number, .. } => {
                self.held.retain(|it| it.number != *number);
                self.store = Store::Free;
                let kept_again = self.kept_again();
                let next = match self.runs {
                    Runs::On => self.save(),
                    Runs::Stopping => self.save().or_else(|| Some(self.stopped())),
                };
                return kept_again.into_iter().chain(next).collect();
            }
            JournalStoreError::Unavailable { .. } => Store::Pauses,
            JournalStoreError::Unreadable { .. }
            | JournalStoreError::AnotherJournal { .. }
            | JournalStoreError::NumberGiven { .. } => Store::Absent,
        };
        let mut outputs = Vec::new();
        if self.keeping == Keeping::Kept || self.store == Store::Absent {
            let reason = error.to_string();
            self.keeping = Keeping::NotKept { reason };
            outputs.push(Output::Keeping(self.keeping.clone()));
        }
        if let Some(newest) = self.held.back().map(|it| it.number) {
            outputs.extend(self.show_through(newest));
        }
        match (self.runs, self.store) {
            (Runs::Stopping, _) => outputs.push(self.stopped()),
            (Runs::On, Store::Pauses) => outputs.push(Output::WakeIn(self.pause)),
            (Runs::On, _) => {}
        }
        self.pause = LONGEST_PAUSE.min(self.pause + self.pause);
        self.let_go();
        outputs
    }

    fn cut_ended(&mut self, now: Timestamp) -> Vec<Output> {
        if self.store != Store::Cuts {
            return vec![];
        }
        self.store = Store::Free;
        let next = match self.runs {
            Runs::On => self.save().or_else(|| self.cut(now)),
            Runs::Stopping => self.save().or_else(|| Some(self.stopped())),
        };
        next.into_iter().collect()
    }

    fn show_through(&mut self, through: EntryNumber) -> Vec<Output> {
        let shown = self.shown;
        let shows = |it: &&Entry| Some(it.number) > shown && it.number <= through;
        let mut outputs = Vec::new();
        for entry in self.held.iter().filter(shows) {
            outputs.push(Output::Publish(Box::new(entry.clone())));
            let answers = Answers::said_by(entry);
            outputs.extend(answers.and_then(|it| take_in(&mut self.refusals, it)));
            if let Some(budget) = Budget::said_by(entry) {
                self.budgets.insert(budget.host.clone(), budget.clone());
                outputs.push(Output::Budget(budget));
            }
        }
        self.shown = shown.max(Some(through));
        outputs
    }

    fn stopped(&self) -> Output {
        let lost = self.unsaved();
        Output::Stopped { lost }
    }

    /// How many entries got a number after the last one that is kept: what is lost if the daemon ends now.
    pub fn unsaved(&self) -> u64 {
        let kept = self.kept.map_or(0, |kept| kept.get().get());
        (self.next.get().get() - 1).saturating_sub(kept)
    }

    /// Lets the oldest entries go that are shown and more than the tail holds. One that waits for the store stays for
    /// longer, and of those [`TailLimit::MOST`] at most. Past that the oldest is never kept, unless the save that runs has
    /// it, and is not shown if it was not.
    ///
    /// What waits takes no place in the tail: a reader who comes while a save runs would find less than was shown, and
    /// with a short tail nothing, as in a journal that is empty.
    fn let_go(&mut self) {
        let through = |held: &VecDeque<Entry>, last: Option<EntryNumber>| {
            held.partition_point(|it| Some(it.number) <= last)
        };
        let first_that_waits = match self.store {
            Store::Absent => self.held.len(),
            Store::Free | Store::Saves { .. } | Store::Cuts | Store::Pauses => {
                through(&self.held, self.kept)
            }
        };
        let waiting = self.held.len() - first_that_waits;
        let too_many = waiting.saturating_sub(TailLimit::MOST);
        self.held
            .drain(first_that_waits..first_that_waits + too_many);
        let shown = through(&self.held, self.shown);
        let past_the_tail = shown.saturating_sub(self.config.tail.get());
        self.held.drain(..past_the_tail.min(first_that_waits));
    }

    /// The last entries that are shown, the oldest first.
    pub fn tail(&self) -> impl Iterator<Item = &Entry> {
        let shown = self
            .held
            .partition_point(|it| Some(it.number) <= self.shown);
        let left_out = shown.saturating_sub(self.config.tail.get());
        self.held.range(left_out..shown)
    }

    /// What each forge said was left, by the name of its host. It stays when its entry leaves the tail. The next run knows
    /// only what its tail says.
    pub fn budgets(&self) -> impl Iterator<Item = &Budget> {
        self.budgets.values()
    }

    /// Until when each forge said last that it refuses, by the name of its host, where it has not answered since. Its moment
    /// may be over. The next run knows only what its tail says.
    pub fn refusals(&self) -> impl Iterator<Item = &Refusal> {
        self.refusals.values()
    }

    /// What there is after the entry `after`, of those that are shown.
    ///
    /// The store is asked only when something after it is not held here, so a store that fails or hangs keeps nothing
    /// from a reader who is up to date.
    pub fn read_after(&self, after: &EntryId) -> Result<Reading, ReadAfterError> {
        if *after.journal() != self.id {
            return Err(ReadAfterError::AnotherJournal {
                journal: self.id.clone(),
                of: after.journal().clone(),
            });
        }
        let after = EntryNumber::new(after.number());
        let Some(newest) = self.shown.filter(|newest| *newest >= after) else {
            return Err(ReadAfterError::LaterThanNewest { newest: self.shown });
        };
        let held_after = |from: EntryNumber| {
            let first = self.held.partition_point(|it| it.number <= from);
            let end = self.held.partition_point(|it| it.number <= newest);
            self.held.range(first..end.max(first))
        };
        let all = newest.get().get() - after.get().get();
        let holds_all = u64::try_from(held_after(after).len()) == Ok(all);
        let from_store_through = self.kept.filter(|kept| !holds_all && *kept > after);
        Ok(Reading {
            from_store_through,
            held: held_after(after).take(READ_AT_ONCE).cloned().collect(),
            keeping: self.keeping.clone(),
            newest,
        })
    }

    pub fn id(&self) -> &JournalId {
        &self.id
    }

    /// The number of the first entry of this run, which says that the daemon started.
    ///
    /// Entries that were shown and not kept had numbers too, so somebody who followed the run before may have seen this
    /// number, and later ones, on other entries.
    pub fn started(&self) -> EntryNumber {
        self.started
    }

    pub fn keeping(&self) -> &Keeping {
        &self.keeping
    }

    pub fn config(&self) -> JournalConfig {
        self.config
    }
}

/// Takes in whether a forge answers. `None` when that is no news.
fn take_in(refusals: &mut BTreeMap<ForgeHost, Refusal>, answers: Answers) -> Option<Output> {
    match answers {
        Answers::NotUntil(refusal) => {
            let before = refusals.insert(refusal.host.clone(), refusal.clone());
            (before.as_ref() != Some(&refusal)).then_some(Output::Refuses(refusal))
        }
        Answers::Now(host) => refusals.remove(&host).map(|_| Output::AnswersAgain(host)),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use chrono::{TimeZone, Utc};

    use super::*;
    use crate::{AskOutcome, AskedBecause, ForgeQuestion, Page, Points, Span, Subject};

    fn noon() -> Timestamp {
        Utc.with_ymd_and_hms(2026, 12, 28, 12, 0, 0).unwrap()
    }

    fn missed(events: u64) -> Happened {
        Happened {
            actor: Some(Actor::Daemon),
            subject: None,
            kind: Kind::EventsMissed { events },
        }
    }

    fn happened(events: u64) -> Input {
        Input::Happened(Box::new(missed(events)))
    }

    fn id() -> JournalId {
        JournalId::new("7f3a9c").unwrap()
    }

    fn holding(entries: usize) -> JournalConfig {
        JournalConfig {
            tail: TailLimit::new(entries).unwrap(),
            ..JournalConfig::default()
        }
    }

    /// A journal that holds ten entries, with nothing kept.
    fn new() -> Journal {
        Journal::new(holding(10), id())
    }

    fn tail(journal: &Journal) -> Vec<u64> {
        numbers(journal.tail())
    }

    fn numbers<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Vec<u64> {
        let entries = entries.into_iter();
        entries.map(|entry| entry.number.get().get()).collect()
    }

    /// What an [`Output`] is, by the numbers of its entries.
    #[derive(Debug, PartialEq, Eq)]
    enum Did {
        Publish(u64),
        /// So much is left.
        Budget(u32),
        Refuses,
        AnswersAgain,
        Save(Vec<u64>),
        Cut,
        WakeIn(i64),
        NotKept,
        KeptAgain,
        /// So many entries are lost.
        Stopped(u64),
    }
    use Did::{Cut as Cuts, KeptAgain, NotKept, Publish, Save, Stopped, WakeIn};

    fn told(journal: &mut Journal, input: Input) -> Vec<Did> {
        let outputs = journal.handle(input, noon()).into_iter();
        let did = outputs.map(|output| match output {
            Output::Publish(entry) => Publish(entry.number.get().get()),
            Output::Budget(budget) => Did::Budget(budget.remaining),
            Output::Refuses(_) => Did::Refuses,
            Output::AnswersAgain(_) => Did::AnswersAgain,
            Output::Keeping(Keeping::Kept) => KeptAgain,
            Output::Keeping(Keeping::NotKept { .. }) => NotKept,
            Output::Save(entries) => Save(numbers(&entries)),
            Output::Cut { .. } => Cuts,
            Output::WakeIn(pause) => WakeIn(pause.num_seconds()),
            Output::Stopped { lost } => Stopped(lost),
        });
        did.collect()
    }

    fn happens(journal: &mut Journal) -> Vec<Did> {
        told(journal, happened(1))
    }

    fn fails(journal: &mut Journal) -> Vec<Did> {
        let reason = "the disk is full".to_owned();
        let error = JournalStoreError::Unavailable { reason };
        told(journal, Input::SaveFailed(error))
    }

    /// The first cut of a run is through, so the next one is far away.
    fn after_its_first_cut() -> Journal {
        let mut journal = new();
        assert_eq!(told(&mut journal, Input::Started), [Save(vec![1])]);
        assert_eq!(told(&mut journal, Input::Saved), [Publish(1), Cuts]);
        assert_eq!(told(&mut journal, Input::CutDone(Cut::Done)), []);
        journal
    }

    #[test]
    fn what_happened_has_its_number_and_moment_at_once_and_is_shown_once_it_is_kept() {
        let mut journal = after_its_first_cut();

        let saves = journal.handle(happened(7), noon());

        let entry = Entry {
            number: EntryNumber::FIRST.next(),
            at: noon(),
            happened: missed(7),
        };
        assert_eq!(saves, [Output::Save(vec![entry.clone()])]);
        assert_eq!(tail(&journal), [1]);
        let later = noon() + TimeDelta::seconds(9);
        let shows = journal.handle(Input::Saved, later);
        assert_eq!(shows, [Output::Publish(Box::new(entry))]);
        assert_eq!(tail(&journal), [1, 2]);
    }

    #[test]
    fn what_happens_while_the_store_is_busy_is_saved_together_after_it() {
        let mut journal = after_its_first_cut();

        assert_eq!(happens(&mut journal), [Save(vec![2])]);
        assert_eq!(happens(&mut journal), []);
        assert_eq!(happens(&mut journal), []);
        let next = told(&mut journal, Input::Saved);
        assert_eq!(next, [Publish(2), Save(vec![3, 4])]);
        assert_eq!(tail(&journal), [1, 2]);
        let last = told(&mut journal, Input::Saved);
        assert_eq!(last, [Publish(3), Publish(4)]);
        assert_eq!(told(&mut journal, Input::Saved), [], "nothing was saved");
    }

    #[test]
    fn a_hundred_entries_that_come_while_a_save_runs_are_one_save() {
        let mut journal = after_its_first_cut();
        assert_eq!(happens(&mut journal), [Save(vec![2])]);
        for _ in 0..100 {
            assert_eq!(happens(&mut journal), []);
        }

        let next = told(&mut journal, Input::Saved);

        assert_eq!(next, [Publish(2), Save((3..=102).collect())]);
    }

    #[test]
    fn a_save_that_failed_is_tried_again_before_anything_is_cut() {
        let mut journal = new();
        told(&mut journal, Input::Started);

        assert_eq!(fails(&mut journal), [NotKept, Publish(1), WakeIn(1)]);
        assert_eq!(happens(&mut journal), [Publish(2)]);
        let again = told(&mut journal, Input::TimePassed);
        assert_eq!(again, [Save(vec![1, 2])]);
        assert_eq!(told(&mut journal, Input::Saved), [KeptAgain, Cuts]);
    }

    #[test]
    fn a_store_that_refuses_what_comes_is_not_tried_again() {
        let mut journal = after_its_first_cut();
        happens(&mut journal);
        let error = JournalStoreError::NumberGiven {
            number: EntryNumber::FIRST,
        };

        let refused = told(&mut journal, Input::SaveFailed(error));

        assert_eq!(refused, [NotKept, Publish(2)]);
        assert_eq!(happens(&mut journal), [Publish(3)]);
        assert_eq!(told(&mut journal, Input::TimePassed), []);
        assert_eq!(told(&mut journal, Input::Stop), [Stopped(2)]);
    }

    #[test]
    fn an_entry_that_can_never_be_kept_is_left_out_and_holds_up_no_other() {
        let mut journal = after_its_first_cut();
        happens(&mut journal);
        happens(&mut journal);
        happens(&mut journal);
        told(&mut journal, Input::Saved);
        let not_writable = |number| {
            let number = EntryNumber::new(NonZeroU64::new(number).unwrap());
            let reason = "it has no JSON".to_owned();
            Input::SaveFailed(JournalStoreError::NotWritable { number, reason })
        };

        assert_eq!(told(&mut journal, not_writable(3)), [Save(vec![4])]);
        let next = told(&mut journal, Input::Saved);
        assert_eq!(next, [Publish(4)]);
        assert_eq!(journal.keeping(), &Keeping::Kept);

        assert_eq!(happens(&mut journal), [Save(vec![5])]);
        assert_eq!(told(&mut journal, not_writable(5)), []);

        // The sixth and the seventh are shown while the store is away.
        happens(&mut journal);
        fails(&mut journal);
        happens(&mut journal);
        told(&mut journal, Input::TimePassed);
        let next = told(&mut journal, not_writable(6));
        assert_eq!(next, [Save(vec![7])], "the seventh still waits");
        let next = told(&mut journal, not_writable(7));
        assert_eq!(next, [KeptAgain], "nothing waits any more");
        assert_eq!(told(&mut journal, Input::Stop), [Stopped(3)]);
    }

    #[test]
    fn while_the_store_fails_entries_are_shown_and_it_is_tried_again_by_time_alone() {
        let mut journal = after_its_first_cut();
        happens(&mut journal);
        happens(&mut journal);

        let failed = fails(&mut journal);
        assert_eq!(failed, [NotKept, Publish(2), Publish(3), WakeIn(1)]);
        assert!(
            matches!(journal.keeping(), Keeping::NotKept { reason } if reason.contains("the disk is full"))
        );
        assert_eq!(happens(&mut journal), [Publish(4)]);

        for pause in [2, 4, 8, 16, 32, 60, 60] {
            let again = told(&mut journal, Input::TimePassed);
            assert_eq!(again, [Save(vec![2, 3, 4])]);
            assert_eq!(fails(&mut journal), [WakeIn(pause)], "it is said once");
        }
        told(&mut journal, Input::TimePassed);
        assert_eq!(happens(&mut journal), [Publish(5)]);
        let kept = told(&mut journal, Input::Saved);
        assert_eq!(
            kept,
            [Save(vec![5])],
            "the fifth is shown, and not kept yet"
        );
        assert_eq!(told(&mut journal, Input::Saved), [KeptAgain]);
        assert_eq!(tail(&journal), [1, 2, 3, 4, 5]);

        happens(&mut journal);
        let failed = fails(&mut journal);
        assert_eq!(failed, [NotKept, Publish(6), WakeIn(1)], "from the start");
    }

    #[test]
    fn the_oldest_entry_goes_when_the_tail_is_full_and_none_that_waits_for_the_store() {
        let mut journal = Journal::new(holding(2), id());
        told(&mut journal, Input::Started);
        for _ in 0..4 {
            happens(&mut journal);
        }
        assert_eq!(tail(&journal), [0; 0]);

        let next = told(&mut journal, Input::Saved);
        assert_eq!(next, [Publish(1), Cuts]);
        let next = told(&mut journal, Input::CutDone(Cut::Done));
        assert_eq!(next, [Save(vec![2, 3, 4, 5])]);
        told(&mut journal, Input::Saved);
        assert_eq!(tail(&journal), [4, 5]);

        // What is shown and not kept waits too, and the tail is as long as ever.
        happens(&mut journal);
        fails(&mut journal);
        happens(&mut journal);
        happens(&mut journal);
        assert_eq!(tail(&journal), [7, 8]);
        assert_eq!(told(&mut journal, Input::TimePassed), [Save(vec![6, 7, 8])]);
    }

    #[test]
    fn the_tail_is_as_long_as_ever_while_entries_wait_for_the_store() {
        let mut journal = Journal::new(holding(1), id());
        told(&mut journal, Input::Started);
        told(&mut journal, Input::Saved);
        told(&mut journal, Input::CutDone(Cut::Done));

        happens(&mut journal);
        happens(&mut journal);

        assert_eq!(tail(&journal), [1]);
        told(&mut journal, Input::Saved);
        assert_eq!(tail(&journal), [2]);
        told(&mut journal, Input::Saved);
        assert_eq!(tail(&journal), [3]);
    }

    #[test]
    fn what_waits_is_bounded_and_what_went_before_it_was_kept_is_a_hole() {
        let mut journal = after_its_first_cut();
        happens(&mut journal);
        for _ in 0..=TailLimit::MOST {
            assert_eq!(happens(&mut journal), []);
        }

        let next = told(&mut journal, Input::Saved);

        let [.., Save(saved)] = &next[..] else {
            panic!("it saves what waits: {next:?}")
        };
        assert_eq!(saved.len(), TailLimit::MOST);
        assert_eq!(saved.first(), Some(&4), "the third was never kept");
        let next = told(&mut journal, Input::Saved);
        assert_eq!(next[0], Publish(4));
        assert_eq!(journal.tail().count(), 10);
    }

    #[test]
    fn a_cut_comes_at_the_start_and_after_a_hundred_entries_and_no_save_waits_for_all_of_it() {
        let mut journal = new();
        told(&mut journal, Input::Started);
        assert_eq!(told(&mut journal, Input::Saved), [Publish(1), Cuts]);
        happens(&mut journal);
        let next = told(&mut journal, Input::CutDone(Cut::MoreMayGo));
        assert_eq!(next, [Save(vec![2])]);
        assert_eq!(told(&mut journal, Input::Saved), [Publish(2), Cuts]);
        assert_eq!(told(&mut journal, Input::CutDone(Cut::MoreMayGo)), [Cuts]);
        assert_eq!(told(&mut journal, Input::CutDone(Cut::Done)), []);

        for number in 3..102 {
            happens(&mut journal);
            assert_eq!(told(&mut journal, Input::Saved), [Publish(number)]);
        }
        happens(&mut journal);
        assert_eq!(told(&mut journal, Input::Saved), [Publish(102), Cuts]);
        // One that fails is left until the next hundred.
        assert_eq!(told(&mut journal, Input::CutFailed), []);
        assert_eq!(happens(&mut journal), [Save(vec![103])]);
    }

    #[test]
    fn a_journal_that_stops_saves_what_waits_once_more() {
        let mut idle = after_its_first_cut();
        assert_eq!(told(&mut idle, Input::Stop), [Stopped(0)]);

        let mut busy = after_its_first_cut();
        happens(&mut busy);
        happens(&mut busy);
        assert_eq!(told(&mut busy, Input::Stop), []);
        let next = told(&mut busy, Input::Saved);
        assert_eq!(next, [Publish(2), Save(vec![3])]);
        assert_eq!(told(&mut busy, Input::Saved), [Publish(3), Stopped(0)]);

        let mut cuts = new();
        told(&mut cuts, Input::Started);
        told(&mut cuts, Input::Saved);
        happens(&mut cuts);
        assert_eq!(told(&mut cuts, Input::Stop), []);
        let next = told(&mut cuts, Input::CutDone(Cut::MoreMayGo));
        assert_eq!(next, [Save(vec![2])]);

        let mut failing = after_its_first_cut();
        happens(&mut failing);
        fails(&mut failing);
        assert_eq!(told(&mut failing, Input::Stop), [Save(vec![2])]);
        assert_eq!(fails(&mut failing), [Stopped(1)]);
        assert_eq!(told(&mut failing, Input::TimePassed), [Save(vec![2])]);
    }

    fn kept(tail: Vec<KeptEntry>, newest: u64) -> KeptJournal {
        KeptJournal {
            id: id(),
            span: Span {
                oldest: EntryNumber::FIRST,
                newest: EntryNumber::new(newest.try_into().unwrap()),
            },
            tail,
        }
    }

    #[test]
    fn the_next_run_goes_on_after_the_last_number_and_says_when_the_last_entry_was() {
        let entry = |number: u64| Entry {
            number: EntryNumber::new(number.try_into().unwrap()),
            at: noon() - TimeDelta::hours(9),
            happened: missed(number),
        };
        let whole = |number| KeptEntry::Entry(Box::new(entry(number)));
        let damaged = |number, at| KeptEntry::Unreadable {
            number: entry(number).number,
            at,
            reason: "it is no entry".to_owned(),
        };
        for (tail_kept, held, last_entry_at) in [
            (
                vec![damaged(815, None), whole(816)],
                vec![816],
                Some(entry(1).at),
            ),
            (
                vec![whole(815), damaged(816, Some(noon()))],
                vec![815],
                Some(noon()),
            ),
            (vec![whole(815), damaged(816, None)], vec![815], None),
        ] {
            let mut journal = Journal::after(holding(10), kept(tail_kept, 816));
            assert_eq!(journal.id(), &id());
            assert_eq!(tail(&journal), held);
            assert_eq!(journal.started().get().get(), 817);

            let started = journal.handle(Input::Started, noon());

            let first = Entry {
                number: journal.started(),
                at: noon(),
                happened: Happened {
                    actor: Some(Actor::Daemon),
                    subject: None,
                    kind: Kind::DaemonStarted { last_entry_at },
                },
            };
            assert_eq!(started, [Output::Save(vec![first])]);
        }
    }

    fn points(remaining: u32) -> Option<Points> {
        Some(Points {
            cost: 1,
            remaining,
            limit: 5000,
            resets_at: noon() + TimeDelta::minutes(40),
        })
    }

    fn asked(host: &str, outcome: AskOutcome) -> Happened {
        Happened {
            actor: Some(Actor::Daemon),
            subject: Some(Subject::Forge {
                host: ForgeHost::new(host).unwrap(),
            }),
            kind: Kind::ForgeAsked {
                question: ForgeQuestion::PullRequests,
                because: AskedBecause::ToldToAsk,
                took_ms: 412,
                outcome,
            },
        }
    }

    fn ask(journal: &mut Journal, host: &str, outcome: AskOutcome) -> Vec<Did> {
        told(journal, Input::Happened(Box::new(asked(host, outcome))))
    }

    /// What is left at each forge.
    fn left(journal: &Journal) -> Vec<(&str, u32)> {
        let budgets = journal.budgets();
        budgets.map(|it| (it.host.as_str(), it.remaining)).collect()
    }

    #[test]
    fn what_is_left_at_a_forge_is_told_right_after_the_entry_that_says_it() {
        let mut journal = after_its_first_cut();
        let points = points(4943);

        ask(&mut journal, "github.com", AskOutcome::Answered { points });

        assert_eq!(left(&journal), [], "the entry is not shown yet");
        let shows = journal.handle(Input::Saved, noon() + TimeDelta::seconds(9));
        let budget = Budget {
            host: ForgeHost::new("github.com").unwrap(),
            said_at: noon(),
            remaining: 4943,
            limit: 5000,
            resets_at: noon() + TimeDelta::minutes(40),
        };
        let [Output::Publish(entry), Output::Budget(told)] = &shows[..] else {
            panic!("{shows:?}");
        };
        assert_eq!((entry.number.get().get(), told), (2, &budget));
        assert_eq!(journal.budgets().collect::<Vec<_>>(), [&budget]);
    }

    #[test]
    fn each_forge_has_what_it_said_last_and_an_answer_that_does_not_say_it_changes_nothing() {
        let mut journal = new();
        told(&mut journal, Input::Started);
        fails(&mut journal);
        let (github, other) = ("github.com", "git.example.org");
        let answered = |left| AskOutcome::Answered {
            points: points(left),
        };
        let unreachable = |points| AskOutcome::Unreachable { points };

        assert_eq!(
            ask(&mut journal, github, answered(10)),
            [Publish(2), Did::Budget(10)]
        );
        ask(&mut journal, other, answered(70));
        ask(&mut journal, github, unreachable(points(9)));
        assert_eq!(left(&journal), [(other, 70), (github, 9)]);

        for (number, says_nothing) in (5..).zip([
            AskOutcome::Answered { points: None },
            unreachable(None),
            AskOutcome::NotSignedIn,
        ]) {
            let did = ask(&mut journal, github, says_nothing);
            assert_eq!(did, [Publish(number)]);
        }
        assert_eq!(left(&journal), [(other, 70), (github, 9)]);

        // GitHub counts in more than one place.
        ask(&mut journal, github, answered(4000));
        assert_eq!(left(&journal), [(other, 70), (github, 4000)]);
    }

    /// Until when each forge refuses.
    fn refuse(journal: &Journal) -> Vec<(&str, Timestamp)> {
        let refusals = journal.refusals();
        refusals.map(|it| (it.host.as_str(), it.until)).collect()
    }

    #[test]
    fn a_forge_refuses_as_it_said_last_until_it_answers_whatever_was_left_before() {
        let mut journal = new();
        told(&mut journal, Input::Started);
        fails(&mut journal);
        let github = "github.com";
        let answered = |points| AskOutcome::Answered { points };
        let unreachable = |points| AskOutcome::Unreachable { points };
        let refused = |minutes| AskOutcome::MustWait {
            until: noon() + TimeDelta::minutes(minutes),
        };
        let until = |minutes| vec![(github, noon() + TimeDelta::minutes(minutes))];
        ask(&mut journal, github, answered(points(2500)));

        let refuses = ask(&mut journal, github, refused(40));
        assert_eq!(refuses, [Publish(3), Did::Refuses]);
        assert_eq!(left(&journal), [(github, 2500)]);
        assert_eq!(refuse(&journal), until(40));
        let again = ask(&mut journal, github, refused(40));
        assert_eq!(again, [Publish(4)], "it is no news");
        ask(&mut journal, github, refused(20));
        assert_eq!(refuse(&journal), until(20), "the last one holds");

        for says_nothing in [unreachable(None), AskOutcome::NotSignedIn] {
            ask(&mut journal, github, says_nothing);
        }
        ask(&mut journal, "git.example.org", answered(None));
        assert_eq!(refuse(&journal), until(20));

        let answers = ask(&mut journal, github, answered(None));
        assert_eq!(answers, [Publish(9), Did::AnswersAgain]);
        assert_eq!(refuse(&journal), []);
        ask(&mut journal, github, refused(40));
        let answers = ask(&mut journal, github, unreachable(points(9)));
        assert_eq!(answers, [Publish(11), Did::AnswersAgain, Did::Budget(9)]);
    }

    #[test]
    fn what_is_left_at_a_forge_stays_when_its_entry_leaves_the_tail() {
        let mut journal = new();
        told(&mut journal, Input::Started);
        fails(&mut journal);
        let points = points(4943);
        ask(&mut journal, "github.com", AskOutcome::Answered { points });

        for _ in 0..20 {
            happens(&mut journal);
        }

        assert!(!tail(&journal).contains(&2));
        assert_eq!(left(&journal), [("github.com", 4943)]);
    }

    #[test]
    fn the_next_run_knows_what_is_left_and_who_refuses_from_its_tail_alone() {
        let entry = |number, happened| Entry {
            number: EntryNumber::new(NonZeroU64::new(number).unwrap()),
            at: noon(),
            happened,
        };
        let answered = |left| AskOutcome::Answered {
            points: points(left),
        };
        let until = noon() + TimeDelta::minutes(40);
        let refused = || AskOutcome::MustWait { until };
        let tail = [
            entry(5, asked("git.example.org", refused())),
            entry(6, asked("github.com", refused())),
            entry(7, asked("github.com", answered(4943))),
            entry(8, asked("github.com", answered(4942))),
            entry(9, missed(1)),
        ];
        let of_the_tail = |tail: &[Entry]| {
            let tail = tail
                .iter()
                .cloned()
                .map(|it| KeptEntry::Entry(Box::new(it)));
            Journal::after(holding(10), kept(tail.collect(), 9))
        };

        assert_eq!(left(&of_the_tail(&tail)), [("github.com", 4942)]);
        let refuses = [("git.example.org", until)];
        assert_eq!(refuse(&of_the_tail(&tail)), refuses);
        assert_eq!(left(&of_the_tail(&tail[4..])), []);
        assert_eq!(refuse(&of_the_tail(&tail[4..])), []);
    }

    #[test]
    fn a_clock_that_is_set_back_changes_no_order() {
        let mut journal = after_its_first_cut();
        let earlier = noon() - TimeDelta::hours(1);

        journal.handle(happened(1), earlier);
        journal.handle(Input::Saved, earlier);

        let moments: Vec<_> = journal.tail().map(|entry| entry.at).collect();
        assert_eq!(tail(&journal), [1, 2]);
        assert_eq!(moments, [noon(), earlier]);
    }

    #[test]
    fn a_tail_holds_one_entry_at_least_and_20_000_at_most() {
        assert_eq!(TailLimit::default().get(), 2_000);
        assert_eq!(TailLimit::new(1).map(TailLimit::get), Ok(1));
        assert_eq!(TailLimit::new(20_000).map(TailLimit::get), Ok(20_000));
        assert_eq!(TailLimit::new(0), Err(TailLimitError::Zero));
        assert_eq!(
            TailLimit::new(20_001),
            Err(TailLimitError::TooMany {
                entries: 20_001,
                most: 20_000
            })
        );
    }

    fn after(number: u64) -> EntryId {
        EntryId::new(id(), number.try_into().unwrap())
    }

    /// The numbers that are read after `number`, through which one, and whether the store is asked, which has `kept`.
    fn read(journal: &Journal, number: u64, kept: &[u64]) -> (Vec<u64>, u64, bool) {
        let reading = journal.read_after(&after(number)).unwrap();
        let asks = reading.needs_store();
        let entry = |number: u64| Entry {
            number: EntryNumber::new(number.try_into().unwrap()),
            at: noon(),
            happened: missed(1),
        };
        let kept = kept.iter().filter(|it| **it > number);
        let entries: Vec<_> = kept
            .map(|it| KeptEntry::Entry(Box::new(entry(*it))))
            .collect();
        let page = entries.first().map(KeptEntry::number).map(|oldest| Page {
            span: Span {
                oldest,
                newest: entries.last().unwrap().number(),
            },
            entries,
        });
        let answer = reading.answer(page.filter(|_| asks));
        let numbers = answer.entries.iter().map(|it| it.number().get().get());
        (numbers.collect(), answer.through.get().get(), asks)
    }

    #[test]
    fn a_reader_is_given_what_is_shown_and_the_store_is_asked_for_what_is_not_held() {
        let mut journal = Journal::new(holding(2), id());
        told(&mut journal, Input::Started);
        told(&mut journal, Input::Saved);
        told(&mut journal, Input::CutDone(Cut::Done));
        for _ in 0..3 {
            happens(&mut journal);
            told(&mut journal, Input::Saved);
        }
        // The fifth waits for the store, which has it already.
        happens(&mut journal);
        let kept = [1, 2, 3, 4, 5];

        assert_eq!(read(&journal, 1, &kept), (vec![2, 3, 4], 4, true));
        assert_eq!(read(&journal, 2, &[]), (vec![3, 4], 4, false));
        assert_eq!(read(&journal, 4, &[]), (vec![], 4, false));
        let too_late = journal.read_after(&after(5)).unwrap_err();
        let newest = Some(EntryNumber::new(4.try_into().unwrap()));
        assert_eq!(too_late, ReadAfterError::LaterThanNewest { newest });

        // Now it is shown and not kept, and so is the sixth.
        fails(&mut journal);
        happens(&mut journal);
        assert_eq!(read(&journal, 1, &[1, 2, 3, 4]).0, [2, 3, 4, 5, 6]);
        let read_now = journal.read_after(&after(4)).unwrap().answer(None);
        assert!(matches!(read_now.keeping, Keeping::NotKept { .. }));
        assert_eq!(read(&journal, 4, &[]), (vec![5, 6], 6, false));
    }

    #[test]
    fn what_is_held_is_not_missing_where_the_store_let_go_of_it() {
        let mut journal = Journal::new(holding(4), id());
        told(&mut journal, Input::Started);
        told(&mut journal, Input::Saved);
        told(&mut journal, Input::CutDone(Cut::Done));
        for _ in 0..5 {
            happens(&mut journal);
            told(&mut journal, Input::Saved);
        }

        // Those from the third on are held, and the store keeps two entries.
        assert_eq!(read(&journal, 1, &[5, 6]), (vec![3, 4, 5, 6], 6, true));
    }

    #[test]
    fn a_reader_is_given_so_many_at_once_and_told_from_where_to_go_on() {
        let kept: Vec<u64> = (1..=1_200).collect();
        let newest = EntryNumber::new(1_200.try_into().unwrap());
        let journal = Journal::after(
            holding(10),
            KeptJournal {
                id: id(),
                span: Span {
                    oldest: EntryNumber::FIRST,
                    newest,
                },
                tail: vec![],
            },
        );

        assert_eq!(read(&journal, 1, &kept[..501]).1, 501);
        assert_eq!(read(&journal, 501, &kept[..1_001]).1, 1_001);
        let (last, through, _) = read(&journal, 1_001, &kept);
        assert_eq!((last.len(), through), (199, 1_200));
        // What is not among them is not there.
        assert_eq!(read(&journal, 1_198, &[1_199]), (vec![1_199], 1_200, true));
    }

    #[test]
    fn a_reader_of_another_journal_is_told_which_one_this_is() {
        let journal = after_its_first_cut();
        let of: JournalId = "000000".parse().unwrap();
        let other = EntryId::new(of.clone(), 1.try_into().unwrap());

        let refused = journal.read_after(&other).unwrap_err();

        let journal = id();
        assert_eq!(refused, ReadAfterError::AnotherJournal { journal, of });
        let empty = new().read_after(&after(1)).unwrap_err();
        assert_eq!(empty, ReadAfterError::LaterThanNewest { newest: None });
    }
}
