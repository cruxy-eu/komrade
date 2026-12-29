//! What to print of a journal that is followed, over streams that break off and daemons that start again.

use komrade_control_api::{RunId, StreamMessage};
use komrade_journal_client::{Entry, JournalChange, Tail};

/// What was printed so far.
#[derive(Debug, Default)]
pub struct Following {
    /// The run of the daemon that was heard last, and `None` before the first.
    run: Option<RunId>,
    /// The number of the last entry of that run that was printed, or 0.
    last: u64,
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
    StartedAgain,
    /// So many entries were let go of before they were read, by a daemon that holds `most`.
    Missing {
        entries: u64,
        most: usize,
    },
}

impl Following {
    /// Whether a daemon was heard.
    pub fn has_begun(&self) -> bool {
        self.run.is_some()
    }

    pub fn heard(&mut self, message: StreamMessage<Tail, JournalChange>) -> Vec<Line> {
        match message {
            StreamMessage::Snapshot(now) | StreamMessage::Resync(now) => {
                self.opened(Some(now.run), now.state)
            }
            StreamMessage::Change(change) => match change.change {
                JournalChange::EntryAdded { entry } => self.new_ones([*entry]),
                JournalChange::Unknown => vec![],
            },
        }
    }

    /// The lines for `tail`, what the daemon holds now in its `run`. Whoever reads it once needs no run.
    pub fn opened(&mut self, run: Option<RunId>, tail: Tail) -> Vec<Line> {
        self.contact = Contact::Held;
        let before = std::mem::replace(&mut self.run, run);
        let mut lines = Vec::new();
        match before {
            None if tail.entries.is_empty() => lines.push(Line::Say(Notice::Nothing)),
            None => {}
            Some(before) => {
                if Some(before) != run {
                    self.last = 0;
                    lines.push(Line::Say(Notice::StartedAgain));
                }
                let oldest = tail.entries.front().map(|entry| entry.number.get());
                let entries = oldest.map_or(0, |oldest| oldest.saturating_sub(self.last + 1));
                if entries > 0 {
                    let most = tail.most;
                    lines.push(Line::Say(Notice::Missing { entries, most }));
                }
            }
        }
        lines.extend(self.new_ones(tail.entries));
        lines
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
        let missing = Line::Say(Notice::Missing {
            entries: 4,
            most: MOST,
        });
        let back = following.heard(StreamMessage::Snapshot(now(1, 8..=10)));
        assert_eq!(back[0], missing);
        assert_eq!(back[1..], printed([8, 9, 10]));
    }

    #[test]
    fn the_numbers_of_another_run_begin_again() {
        let mut following = Following::default();
        let empty = following.heard(StreamMessage::Snapshot(now(1, [])));
        assert_eq!(empty, [Line::Say(Notice::Nothing)]);
        following.heard(StreamMessage::Resync(now(1, 1..=3)));

        let again = following.heard(StreamMessage::Snapshot(now(2, 1..=2)));

        assert_eq!(again[0], Line::Say(Notice::StartedAgain));
        assert_eq!(again[1..], printed([1, 2]));
    }
}
