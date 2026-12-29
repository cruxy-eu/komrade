//! What is decided, as far as I read of the decision log.

use std::collections::BTreeSet;

use komrade_kernel::QuestionId;
use komrade_questions_api::{LogPage, ReadLog};

use crate::open::{self, Toward};
use crate::question::{DecidedQuestion, ItemId};
use crate::state::{Kept, RowView};

/// What came of reading the decision log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogSaid {
    Page(LogPage),
    /// The daemon that answers keeps none.
    NotServed,
    /// The question before which I read is not in it any more.
    NotInIt,
    NotRead {
        reason: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Log {
    kept: Kept,
    /// The newest first.
    rows: Vec<RowView>,
    at: Option<ItemId>,
    older: Option<QuestionId>,
    unreadable: BTreeSet<QuestionId>,
    not_read: Option<String>,
    on_the_way: Option<ReadLog>,
    /// Whether something ended since the last ones were asked for.
    is_behind: bool,
}

impl Log {
    pub(crate) fn kept(&self) -> Kept {
        self.kept
    }

    pub(crate) fn rows(&self) -> &[RowView] {
        &self.rows
    }

    pub(crate) fn selected(&self) -> Option<&ItemId> {
        self.at.as_ref()
    }

    pub(crate) fn has_older(&self) -> bool {
        self.older.is_some()
    }

    pub(crate) fn unreadable(&self) -> usize {
        self.unreadable.len()
    }

    pub(crate) fn not_read(&self) -> Option<&str> {
        self.not_read.as_deref()
    }

    /// These are all of them.
    pub(crate) fn is(&mut self, decided: Vec<DecidedQuestion>) {
        self.kept = Kept::Kept;
        self.rows = decided.into_iter().map(RowView::from).collect();
        self.older = None;
        self.stays_at_a_row();
    }

    pub(crate) fn select(&mut self, id: ItemId) {
        if self.rows.iter().any(|it| it.question.id == id) {
            self.at = Some(id);
        }
    }

    pub(crate) fn select_the_first(&mut self) {
        self.at = self.rows.first().map(|it| it.question.id.clone());
    }

    /// Goes one further. At the last one it reads those before it.
    pub(crate) fn go(&mut self, toward: Toward) -> Option<ReadLog> {
        open::go(&self.rows, &mut self.at, toward);
        let last = self.rows.last().map(|it| &it.question.id);
        match toward {
            Toward::Next if last == self.at.as_ref() => self.read_older(),
            Toward::Next | Toward::Previous => None,
        }
    }

    /// Reads the last ones, also when they were read before: more may have ended, or is known better now.
    pub(crate) fn read_the_last(&mut self) -> Option<ReadLog> {
        if self.on_the_way.is_some() {
            self.is_behind = true;
            return None;
        }
        self.is_behind = false;
        self.asks(ReadLog::default())
    }

    pub(crate) fn read_older(&mut self) -> Option<ReadLog> {
        if self.on_the_way.is_some() {
            return None;
        }
        let before = Some(self.older.clone()?);
        self.asks(ReadLog { before })
    }

    fn asks(&mut self, read: ReadLog) -> Option<ReadLog> {
        self.on_the_way = Some(read.clone());
        Some(read)
    }

    /// Takes what came of `read`, and says what to read next.
    pub(crate) fn said(&mut self, read: &ReadLog, said: LogSaid) -> Option<ReadLog> {
        if self.on_the_way.as_ref() != Some(read) {
            return None;
        }
        self.on_the_way = None;
        self.not_read = None;
        match said {
            LogSaid::Page(page) => {
                self.kept = Kept::Kept;
                self.take(read, page);
                self.stays_at_a_row();
            }
            LogSaid::NotServed => {
                *self = Self {
                    kept: Kept::NotYet,
                    ..Self::default()
                };
                return None;
            }
            LogSaid::NotInIt => {
                self.older = None;
                self.is_behind = true;
            }
            LogSaid::NotRead { reason } => {
                self.not_read = Some(reason);
                self.is_behind = false;
                return None;
            }
        }
        if self.is_behind {
            return self.read_the_last();
        }
        // A part of which nothing can be read has no row that leads further.
        match self.rows.is_empty() {
            true => self.read_older(),
            false => None,
        }
    }

    fn take(&mut self, read: &ReadLog, page: LogPage) {
        let unreadable = page.unreadable.into_iter().map(|it| it.id);
        let rows: Vec<_> = page
            .questions
            .iter()
            .map(|it| RowView::from(DecidedQuestion::from(it)))
            .collect();
        let is_new = |row: &RowView| rows.iter().any(|it| it.question.id == row.question.id);
        if read.before.is_some() {
            self.rows.retain(|it| !is_new(it));
            self.rows.extend(rows);
            self.unreadable.extend(unreadable);
            self.older = page.older;
            return;
        }
        // What I read before of the older ones stays, when nothing is missing between them.
        let last = rows.last().map(|it| &it.question.id);
        let joins = self
            .rows
            .iter()
            .position(|it| Some(&it.question.id) == last);
        match joins {
            Some(joins) => {
                let mut older = self.rows.split_off(joins + 1);
                older.retain(|it| !is_new(it));
                if older.is_empty() {
                    self.older = page.older;
                }
                self.rows = rows;
                self.rows.extend(older);
                self.unreadable.extend(unreadable);
            }
            None => {
                self.rows = rows;
                self.unreadable = unreadable.collect();
                self.older = page.older;
            }
        }
    }

    fn stays_at_a_row(&mut self) {
        let at = self.at.as_ref();
        if !self.rows.iter().any(|it| at == Some(&it.question.id)) {
            self.select_the_first();
        }
    }
}
