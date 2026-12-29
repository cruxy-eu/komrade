//! What to print of a journal that is followed, over streams that break off and daemons that start again.

use std::collections::VecDeque;
use std::num::NonZeroU64;

use komrade_control_api::{RunId, StreamMessage};
use komrade_journal_client::{
    EntriesAfter, Entry, EntryId, JournalChange, JournalId, Keeping, Tail,
};

/// What was printed so far, and what waits to be.
///
/// The number of an entry is one more than that of the entry before it. So where one is not, the entries between them
/// are [wanted](Self::wants), nothing after them is printed before they are read, and what the daemon does not have
/// either is missing.
#[derive(Debug, Default)]
pub struct Following {
    /// The run of the daemon that was heard last, and `None` before the first.
    run: Option<RunId>,
    /// The journal that was heard last, and `None` before the first.
    journal: Option<JournalId>,
    /// The number of the last entry of that journal that was printed or said to be missing, or 0.
    last: u64,
    reads: Reads,
    waiting: VecDeque<Waits>,
    /// What was heard last of whether it is kept.
    keeping: Option<Keeping>,
    contact: Contact,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Reads {
    /// Only what is missing before something that waits.
    #[default]
    Gaps,
    ToTheNewest,
}

/// What the stream brought, in its order.
#[derive(Debug)]
enum Waits {
    Entry(Box<Entry>),
    Keeping(Keeping),
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Contact {
    #[default]
    Held,
    /// It was said.
    Lost,
}

/// One thing to print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    Entry { id: EntryId, entry: Box<Entry> },
    Say(Notice),
}

/// What komrade says next to the entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The journal is empty.
    Nothing,
    /// Nothing came after the entry that was asked for.
    NothingSince,
    /// The last entry that was printed, with which the command can be asked for those after it.
    GoesOnFrom {
        entry: EntryId,
    },
    Lost {
        reason: String,
    },
    /// The archive is another one, or the journal could not be read there: its numbers say nothing of those before.
    AnotherJournal,
    /// The daemon that started gives the numbers from this one on to other entries than those that were printed.
    GivenAgain {
        from: u64,
    },
    NotKept {
        reason: String,
    },
    KeptAgain,
    /// So many entries were never kept, or were let go of since.
    Missing {
        entries: u64,
    },
    /// The daemon keeps this one and cannot read it.
    Unreadable {
        number: u64,
        reason: String,
    },
    /// So many entries were not handed over.
    NotRead {
        entries: u64,
        reason: String,
    },
}

impl Following {
    /// Prints what comes after `entry`, from what is [read](Self::read) first.
    pub fn since(entry: &EntryId) -> Self {
        Self {
            journal: Some(entry.journal().clone()),
            last: entry.number().get(),
            reads: Reads::ToTheNewest,
            ..Self::default()
        }
    }

    /// Whether a daemon was heard.
    pub fn has_begun(&self) -> bool {
        self.journal.is_some()
    }

    /// The last entry that was printed, while what happens is kept: the number of one that is not may be given again.
    pub fn goes_on_from(&self) -> Option<EntryId> {
        let is_kept = self.keeping == Some(Keeping::Kept);
        self.last_entry().filter(|_| is_kept)
    }

    fn last_entry(&self) -> Option<EntryId> {
        Some(EntryId::new(
            self.journal.clone()?,
            NonZeroU64::new(self.last)?,
        ))
    }

    /// The entry after which the daemon has to be asked to [read](Self::read), before anything more is printed.
    pub fn wants(&self) -> Option<EntryId> {
        let is_wanted = match (self.reads, self.waiting.front()) {
            (Reads::ToTheNewest, _) => true,
            (Reads::Gaps, Some(Waits::Entry(next))) => next.number.get() > self.last + 1,
            (Reads::Gaps, _) => false,
        };
        self.last_entry().filter(|_| is_wanted)
    }

    pub fn heard(&mut self, message: StreamMessage<Tail, JournalChange>) -> Vec<Line> {
        match message {
            StreamMessage::Snapshot(now) | StreamMessage::Resync(now) => {
                self.opened(Some(now.run), now.state)
            }
            StreamMessage::Change(change) => {
                match change.change {
                    JournalChange::EntryAdded { entry } => {
                        self.waiting.push_back(Waits::Entry(entry));
                    }
                    JournalChange::KeepingChanged { keeping } => {
                        self.waiting.push_back(Waits::Keeping(keeping));
                    }
                    // The number of the next entry says it too, and what was only not shown can be read by now.
                    JournalChange::EntriesMissing { .. } | JournalChange::Unknown => {}
                }
                self.print_what_waits()
            }
        }
    }

    /// The lines for `tail`, what the daemon holds now in its `run`. Whoever reads it once needs no run.
    pub fn opened(&mut self, run: Option<RunId>, tail: Tail) -> Vec<Line> {
        self.contact = Contact::Held;
        let run_before = std::mem::replace(&mut self.run, run);
        let before = self.journal.replace(tail.journal.clone());
        let mut lines = Vec::new();
        match before {
            None if tail.entries.is_empty() => lines.push(Line::Say(Notice::Nothing)),
            None => {}
            Some(before) if before != tail.journal => {
                self.last = 0;
                self.reads = Reads::Gaps;
                lines.push(Line::Say(Notice::AnotherJournal));
            }
            Some(_) => {
                let from = tail.started.get();
                let is_another_run = run_before.is_some() && run_before != run;
                if is_another_run && self.last >= from {
                    self.last = from - 1;
                    lines.push(Line::Say(Notice::GivenAgain { from }));
                }
            }
        }
        // The tail has all that waited, or it is a gap before the tail.
        self.waiting.clear();
        let entries = tail.entries.into_iter().map(Box::new);
        self.waiting.extend(entries.map(Waits::Entry));
        self.waiting.push_back(Waits::Keeping(tail.keeping));
        lines.extend(self.print_what_waits());
        lines
    }

    /// The lines for what the daemon has after the entry that was [wanted](Self::wants).
    pub fn read(&mut self, after: EntriesAfter) -> Vec<Line> {
        let before = self.last;
        let through = after.through.number().get();
        let entries = after
            .entries
            .into_iter()
            .map(|it| (it.number.get(), Ok(it)));
        let unreadable = after.unreadable.into_iter();
        let unreadable = unreadable.map(|it| (it.number.get(), Err(it.reason)));
        let mut found: Vec<_> = entries.chain(unreadable).collect();
        found.sort_by_key(|(number, _)| *number);
        let mut lines = Vec::new();
        for (number, entry) in found {
            if number <= self.last {
                continue;
            }
            lines.extend(self.missing_before(number));
            match entry {
                Ok(entry) => lines.extend(self.print(Box::new(entry))),
                Err(reason) => {
                    self.last = number;
                    lines.push(Line::Say(Notice::Unreadable { number, reason }));
                }
            }
        }
        lines.extend(self.missing_before(through.saturating_add(1)));
        if through >= after.newest.get() {
            self.reads = Reads::Gaps;
        }
        if self.last == before {
            // To ask the same again would bring the same.
            self.reads = Reads::Gaps;
            lines.extend(self.gap().and_then(|(_, next)| self.missing_before(next)));
        }
        lines.extend(self.print_what_waits());
        lines
    }

    /// The lines for what was [wanted](Self::wants) when the daemon does not hand it over: the others go on.
    pub fn not_read(&mut self, reason: String) -> Vec<Line> {
        self.reads = Reads::Gaps;
        let mut lines = Vec::new();
        if let Some((entries, next)) = self.gap() {
            self.last = next - 1;
            lines.push(Line::Say(Notice::NotRead { entries, reason }));
        }
        lines.extend(self.print_what_waits());
        lines
    }

    /// How many entries are missing before the next one that waits, and the number of that one.
    fn gap(&self) -> Option<(u64, u64)> {
        let Some(Waits::Entry(next)) = self.waiting.front() else {
            return None;
        };
        let next = next.number.get();
        let entries = next.saturating_sub(self.last.saturating_add(1));
        (entries > 0).then_some((entries, next))
    }

    /// Says that every entry between the last one and `number` is missing, when there is room for one.
    fn missing_before(&mut self, number: u64) -> Option<Line> {
        let entries = number.saturating_sub(self.last.saturating_add(1));
        if entries == 0 {
            return None;
        }
        self.last = number - 1;
        Some(Line::Say(Notice::Missing { entries }))
    }

    fn print_what_waits(&mut self) -> Vec<Line> {
        let mut lines = Vec::new();
        while self.wants().is_none() {
            match self.waiting.pop_front() {
                None => break,
                Some(Waits::Entry(entry)) => lines.extend(self.print(entry)),
                Some(Waits::Keeping(now)) => lines.extend(self.is_kept(now)),
            }
        }
        lines
    }

    /// `None` for one that was printed before.
    fn print(&mut self, entry: Box<Entry>) -> Option<Line> {
        if entry.number.get() <= self.last {
            return None;
        }
        self.last = entry.number.get();
        let id = EntryId::new(self.journal.clone()?, entry.number);
        Some(Line::Entry { id, entry })
    }

    /// What to say of whether the journal is kept, when that is news.
    fn is_kept(&mut self, now: Keeping) -> Option<Line> {
        let before = self.keeping.replace(now.clone());
        if before.as_ref() == Some(&now) {
            return None;
        }
        match now {
            Keeping::NotKept { reason } => Some(Line::Say(Notice::NotKept { reason })),
            Keeping::Kept => matches!(before, Some(Keeping::NotKept { .. }))
                .then_some(Line::Say(Notice::KeptAgain)),
            Keeping::Unknown => None,
        }
    }

    /// That the daemon is not heard, once until it is again.
    pub fn lost(&mut self, reason: String) -> Vec<Line> {
        match std::mem::replace(&mut self.contact, Contact::Lost) {
            Contact::Held => vec![Line::Say(Notice::Lost { reason })],
            Contact::Lost => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_control_api::{Change, Revision, Snapshot};
    use komrade_journal_client::{Kind, UnreadableEntry};

    use super::*;

    const MOST: usize = 3;

    fn entry(number: u64) -> Entry {
        Entry {
            number: number.try_into().unwrap(),
            at: "2026-12-28T13:57:40Z".parse().unwrap(),
            actor: None,
            subject: None,
            kind: Kind::EventsMissed { events: number },
        }
    }

    fn id(number: u64) -> EntryId {
        EntryId::new("7f3a9c".parse().unwrap(), number.try_into().unwrap())
    }

    /// What the daemon has after an entry: `numbers` through `through`, of a journal that goes on to `newest`.
    fn page(numbers: impl IntoIterator<Item = u64>, through: u64, newest: u64) -> EntriesAfter {
        EntriesAfter {
            entries: numbers.into_iter().map(entry).collect(),
            unreadable: vec![],
            through: id(through),
            newest: newest.try_into().unwrap(),
        }
    }

    fn missing(entries: u64) -> Line {
        Line::Say(Notice::Missing { entries })
    }

    fn tail(numbers: impl IntoIterator<Item = u64>) -> Tail {
        Tail {
            journal: "7f3a9c".parse().unwrap(),
            started: std::num::NonZeroU64::MIN,
            keeping: Keeping::Kept,
            most: MOST,
            entries: numbers.into_iter().map(entry).collect(),
        }
    }

    fn now(run: u64, numbers: impl IntoIterator<Item = u64>) -> Snapshot<Tail> {
        Snapshot {
            run: RunId::from_random_bits(run),
            revision: Revision::INITIAL,
            state: tail(numbers),
        }
    }

    fn printed(numbers: impl IntoIterator<Item = u64>) -> Vec<Line> {
        numbers
            .into_iter()
            .map(|it| Line::Entry {
                id: id(it),
                entry: Box::new(entry(it)),
            })
            .collect()
    }

    #[test]
    fn an_entry_is_printed_once_whatever_brings_it() {
        let mut following = Following::default();
        let added = |number| {
            StreamMessage::Change(Change {
                revision: Revision::INITIAL,
                change: JournalChange::EntryAdded {
                    entry: Box::new(entry(number)),
                },
            })
        };

        assert!(!following.has_begun());
        // What the daemon let go of before I looked is no loss of mine.
        let first = following.heard(StreamMessage::Snapshot(now(1, 5..=6)));
        assert_eq!(first, printed([5, 6]));
        assert!(following.has_begun());
        assert_eq!(following.heard(added(7)), printed([7]));
        assert_eq!(following.heard(added(7)), []);
        let behind = following.heard(StreamMessage::Resync(now(1, 6..=8)));
        assert_eq!(behind, printed([8]));
    }

    #[test]
    fn what_came_while_contact_was_lost_is_read_before_what_comes_after_it() {
        let mut following = Following::default();
        following.heard(StreamMessage::Snapshot(now(1, [1])));
        let reason = || "the daemon does not answer".to_owned();

        let lost = Line::Say(Notice::Lost { reason: reason() });
        assert_eq!(following.lost(reason()), std::slice::from_ref(&lost));
        assert_eq!(following.lost(reason()), [], "it is said once");
        let back = following.heard(StreamMessage::Snapshot(now(1, 1..=3)));
        assert_eq!(back, printed([2, 3]));
        assert_eq!(following.wants(), None);

        assert_eq!(following.lost(reason()), [lost]);
        assert_eq!(following.heard(StreamMessage::Snapshot(now(1, 8..=10))), []);
        assert_eq!(following.wants(), Some(id(3)));
        assert_eq!(following.read(page([4, 5], 5, 10)), printed([4, 5]));
        assert_eq!(following.wants(), Some(id(5)));
        let rest = following.read(page(6..=10, 10, 10));
        assert_eq!(rest, printed(6..=10), "each of them once");
        assert_eq!(following.wants(), None);
    }

    #[test]
    fn what_the_daemon_does_not_have_either_is_missing() {
        let mut following = Following::default();
        // One is missing within the tail, too.
        let first = following.heard(StreamMessage::Snapshot(now(1, [1, 5, 7])));
        assert_eq!(first, printed([1]));

        let mut read = page([5], 6, 7);
        read.unreadable.push(UnreadableEntry {
            number: 3.try_into().unwrap(),
            reason: "it is damaged".to_owned(),
        });
        let lines = following.read(read);

        let unreadable = Line::Say(Notice::Unreadable {
            number: 3,
            reason: "it is damaged".to_owned(),
        });
        assert_eq!(
            lines[..4],
            [missing(1), unreadable, missing(1), printed([5])[0].clone()]
        );
        assert_eq!(lines[4..], [missing(1), printed([7])[0].clone()]);
        assert_eq!(following.wants(), None);
    }

    #[test]
    fn a_daemon_that_reads_nothing_or_brings_nothing_new_holds_up_no_later_entry() {
        let gap = || {
            let mut following = Following::default();
            following.heard(StreamMessage::Snapshot(now(1, [1])));
            following.heard(StreamMessage::Snapshot(now(1, [4])));
            assert_eq!(following.wants(), Some(id(1)));
            following
        };
        let reason = || "the disk is slow".to_owned();

        let not_read = Line::Say(Notice::NotRead {
            entries: 2,
            reason: reason(),
        });
        let lines = gap().not_read(reason());
        assert_eq!(lines, [not_read, printed([4])[0].clone()]);
        let lines = gap().read(page([], 1, 4));
        assert_eq!(lines, [missing(2), printed([4])[0].clone()]);
    }

    #[test]
    fn since_an_entry_all_pages_come_first_and_then_what_is_followed() {
        let mut following = Following::since(&id(2));

        assert_eq!(following.wants(), Some(id(2)));
        assert_eq!(following.read(page([3, 4], 4, 6)), printed([3, 4]));
        assert_eq!(following.wants(), Some(id(4)));
        assert_eq!(following.read(page([5, 6], 6, 6)), printed([5, 6]));
        assert_eq!(following.wants(), None);
        assert_eq!(
            following.goes_on_from(),
            None,
            "whether it is kept is not known"
        );
        // The run began with the third, and nobody was shown its number for another entry.
        let followed = following.heard(StreamMessage::Snapshot(of_run(2, 3, 5..=7)));
        assert_eq!(followed, printed([7]));
        assert_eq!(following.goes_on_from(), Some(id(7)));

        let mut up_to_date = Following::since(&id(6));
        assert_eq!(up_to_date.read(page([], 6, 6)), []);
        assert_eq!(up_to_date.wants(), None);
    }

    /// The tail of the run `run`, which began with the entry `started`.
    fn of_run(run: u64, started: u64, numbers: impl IntoIterator<Item = u64>) -> Snapshot<Tail> {
        let mut now = now(run, numbers);
        now.state.started = started.try_into().unwrap();
        now
    }

    #[test]
    fn the_numbers_go_on_in_the_next_run_and_one_that_is_given_again_is_said() {
        let mut following = Following::default();
        let empty = following.heard(StreamMessage::Snapshot(now(1, [])));
        assert_eq!(empty, [Line::Say(Notice::Nothing)]);
        following.heard(StreamMessage::Resync(now(1, 1..=3)));

        let next = following.heard(StreamMessage::Snapshot(of_run(2, 4, 3..=5)));
        assert_eq!(next, printed([4, 5]));

        // The third run knows of nothing after 4: the fifth was shown, and never kept.
        let third = following.heard(StreamMessage::Snapshot(of_run(3, 5, 3..=5)));
        assert_eq!(third[0], Line::Say(Notice::GivenAgain { from: 5 }));
        assert_eq!(third[1..], printed([5]));
        let behind = following.heard(StreamMessage::Resync(of_run(3, 5, 4..=6)));
        assert_eq!(behind, printed([6]), "it is said once");
    }

    #[test]
    fn another_journal_begins_anew() {
        let mut following = Following::default();
        following.heard(StreamMessage::Snapshot(now(1, 1..=3)));
        let mut other = now(2, 1..=2);
        other.state.journal = "000000".parse().unwrap();

        let lines = following.heard(StreamMessage::Snapshot(other));

        assert_eq!(lines[0], Line::Say(Notice::AnotherJournal));
        let of_the_other = lines[1..].iter().map(|line| match line {
            Line::Entry { id, .. } => id.to_string(),
            Line::Say(notice) => panic!("{notice:?}"),
        });
        let ids: Vec<_> = of_the_other.collect();
        assert_eq!(ids, ["entry-000000-1", "entry-000000-2"]);
    }

    #[test]
    fn that_nothing_is_kept_is_said_once_and_so_is_that_it_is_again() {
        let mut following = Following::default();
        let not_kept = || Keeping::NotKept {
            reason: "the disk is full".to_owned(),
        };
        let changed = |keeping| {
            StreamMessage::Change(Change {
                revision: Revision::INITIAL,
                change: JournalChange::KeepingChanged { keeping },
            })
        };
        let mut failing = now(1, [1]);
        failing.state.keeping = not_kept();

        let first = following.heard(StreamMessage::Snapshot(failing));
        assert_eq!(first[..1], printed([1]));
        let reason = "the disk is full".to_owned();
        assert_eq!(first[1..], [Line::Say(Notice::NotKept { reason })]);
        assert_eq!(following.heard(changed(not_kept())), []);
        let again = following.heard(changed(Keeping::Kept));
        assert_eq!(again, [Line::Say(Notice::KeptAgain)]);
        assert_eq!(following.heard(changed(Keeping::Kept)), []);
    }
}
