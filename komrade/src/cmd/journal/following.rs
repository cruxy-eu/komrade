//! What to print of a journal that is followed, over streams that break off and daemons that start again.

use komrade_control_api::{RunId, StreamMessage};
use komrade_journal_client::{Entry, JournalChange, JournalId, Keeping, Tail};

/// What was printed so far.
#[derive(Debug, Default)]
pub struct Following {
    /// The run of the daemon that was heard last, and `None` before the first.
    run: Option<RunId>,
    /// The journal that was heard last, and `None` before the first.
    journal: Option<JournalId>,
    /// The number of the last entry of that journal that was printed, or 0.
    last: u64,
    /// What was heard last of whether it is kept.
    keeping: Option<Keeping>,
    contact: Contact,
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
    Entry(Box<Entry>),
    Say(Notice),
}

/// What komrade says next to the entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The journal is empty.
    Nothing,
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
    /// So many entries were let go of before they were read.
    Missing {
        entries: u64,
    },
}

impl Following {
    /// Whether a daemon was heard.
    pub fn has_begun(&self) -> bool {
        self.journal.is_some()
    }

    pub fn heard(&mut self, message: StreamMessage<Tail, JournalChange>) -> Vec<Line> {
        match message {
            StreamMessage::Snapshot(now) | StreamMessage::Resync(now) => {
                self.opened(Some(now.run), now.state)
            }
            StreamMessage::Change(change) => match change.change {
                JournalChange::EntryAdded { entry } => self.new_ones([*entry]),
                JournalChange::KeepingChanged { keeping } => {
                    self.is_kept(keeping).into_iter().collect()
                }
                JournalChange::EntriesMissing { through, .. } => {
                    self.missing_through(through.get()).into_iter().collect()
                }
                JournalChange::Unknown => vec![],
            },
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
                lines.push(Line::Say(Notice::AnotherJournal));
            }
            Some(_) => {
                let from = tail.started.get();
                if run_before != run && self.last >= from {
                    self.last = from - 1;
                    lines.push(Line::Say(Notice::GivenAgain { from }));
                }
                if let Some(oldest) = tail.entries.front() {
                    lines.extend(self.missing_through(oldest.number.get() - 1));
                }
            }
        }
        lines.extend(self.new_ones(tail.entries));
        lines.extend(self.is_kept(tail.keeping));
        lines
    }

    /// That nothing up to the entry `through` comes any more, when some of it was not printed.
    fn missing_through(&mut self, through: u64) -> Option<Line> {
        let entries = through
            .checked_sub(self.last)
            .filter(|entries| *entries > 0)?;
        self.last = through;
        Some(Line::Say(Notice::Missing { entries }))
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

    fn new_ones(&mut self, entries: impl IntoIterator<Item = Entry>) -> Vec<Line> {
        let mut lines = Vec::new();
        for entry in entries {
            if entry.number.get() > self.last {
                self.last = entry.number.get();
                lines.push(Line::Entry(Box::new(entry)));
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use komrade_control_api::{Change, Revision, Snapshot};
    use komrade_journal_client::Kind;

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
            .map(|it| Line::Entry(Box::new(entry(it))))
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
    fn what_came_while_contact_was_lost_follows_and_a_gap_is_said() {
        let mut following = Following::default();
        following.heard(StreamMessage::Snapshot(now(1, [1])));
        let reason = || "the daemon does not answer".to_owned();

        let lost = Line::Say(Notice::Lost { reason: reason() });
        assert_eq!(following.lost(reason()), std::slice::from_ref(&lost));
        assert_eq!(following.lost(reason()), [], "it is said once");
        let back = following.heard(StreamMessage::Snapshot(now(1, 1..=3)));
        assert_eq!(back, printed([2, 3]));

        assert_eq!(following.lost(reason()), [lost]);
        let missing = Line::Say(Notice::Missing { entries: 4 });
        let back = following.heard(StreamMessage::Snapshot(now(1, 8..=10)));
        assert_eq!(back[0], missing);
        assert_eq!(back[1..], printed([8, 9, 10]));

        let let_go = |from: u64, through: u64| {
            StreamMessage::Change(Change {
                revision: Revision::INITIAL,
                change: JournalChange::EntriesMissing {
                    from: from.try_into().unwrap(),
                    through: through.try_into().unwrap(),
                },
            })
        };
        let missing = Line::Say(Notice::Missing { entries: 2 });
        assert_eq!(following.heard(let_go(11, 12)), [missing]);
        assert_eq!(following.heard(let_go(11, 12)), [], "it is said once");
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
        assert_eq!(lines[1..], printed([1, 2]));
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
