//! Which entries are listed: the facts or everything, with the words in them.

use komrade_journal_api::{Class, Entry};

use crate::words;

/// Which of the two sorts of entries are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Facts,
    /// Komrade's own traffic too.
    Everything,
}

/// What the entries have to be to be listed. Nothing that is missing here leaves one out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub shown: Shown,
    /// An entry has each of them, in any order.
    pub words: String,
}

impl Shown {
    fn has(self, entry: &Entry) -> bool {
        match (self, entry.class) {
            // What is hidden is missed, so what is not known to be traffic is a fact.
            (Self::Everything, _) | (Self::Facts, Class::Fact | Class::Unknown) => true,
            (Self::Facts, Class::Traffic) => false,
        }
    }
}

impl Filter {
    pub(crate) fn lets_in(&self, entry: &Entry) -> bool {
        self.shown.has(entry) && self.has_the_words(entry)
    }

    fn has_the_words(&self, entry: &Entry) -> bool {
        if self.words.trim().is_empty() {
            return true;
        }
        let line = words::line(entry).to_lowercase();
        let words = self.words.to_lowercase();
        words.split_whitespace().all(|word| line.contains(word))
    }

    /// Whether it leaves out more than what is [shown](Shown) does.
    pub fn is_narrowed(&self) -> bool {
        !self.words.trim().is_empty()
    }

    /// Without what narrows it.
    pub(crate) fn widened(&self) -> Self {
        Self {
            shown: self.shown,
            ..Self::default()
        }
    }
}
