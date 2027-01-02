//! What is decided, as far as I read of the decision log.

use std::collections::BTreeSet;

use komrade_hq_shell::Timestamp;
use komrade_kernel::QuestionId;
use komrade_questions_api::{LogPage, Over, ReadLog};

use crate::open::{self, Toward};
use crate::question::{DecidedQuestion, ItemId};
use crate::state::{Kept, RowIs, RowView};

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

/// Which daemon was asked for what is on the way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum AskedOf {
    #[default]
    TheOneThatRuns,
    AnEarlierOne,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Log {
    kept: Kept,
    /// What I read of it, the newest first.
    read: Vec<RowView>,
    /// What the daemon told of those that ended last. It tells that before it is in the log.
    told: Vec<DecidedQuestion>,
    /// Both together, each question once.
    rows: Vec<RowView>,
    at: Option<ItemId>,
    older: Option<QuestionId>,
    unreadable: BTreeSet<QuestionId>,
    not_read: Option<String>,
    on_the_way: Option<ReadLog>,
    asked_of: AskedOf,
    /// Whether what I read before may have changed since without anybody telling it.
    was_not_told: bool,
    /// Those before this one were read, and are to be read again.
    again: Option<QuestionId>,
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

    /// These are the ones that ended last, as the daemon tells it.
    pub(crate) fn hears(&mut self, over: &[Over]) {
        self.told = over.iter().map(DecidedQuestion::from).collect();
        self.joins();
    }

    /// The stream begins anew, and says only what ended a moment ago: an answer to an older one may have changed meanwhile.
    pub(crate) fn was_not_told(&mut self) {
        self.was_not_told = !self.read.is_empty();
    }

    /// Another daemon runs now, and what is on the way may be from the one before.
    pub(crate) fn is_another_daemon(&mut self) {
        self.asked_of = AskedOf::AnEarlierOne;
    }

    /// The question `id` was deleted. I go on to the one after it.
    pub(crate) fn lets_go(&mut self, id: &QuestionId) {
        let gone = ItemId::Question(id.clone());
        if self.at.as_ref() == Some(&gone) {
            let at = self.rows.iter().position(|it| it.question.id == gone);
            let next =
                at.and_then(|at| self.rows.get(at + 1).or(self.rows.get(at.checked_sub(1)?)));
            self.at = next.map(|it| it.question.id.clone());
        }
        self.unreadable.remove(id);
        self.told.retain(|it| it.question.id != gone);
        self.takes_out(&gone);
        self.joins();
    }

    /// Takes the row `id` out of what was read. Where an older part began at it, that begins at the row before it now.
    fn takes_out(&mut self, id: &ItemId) {
        let Some(at) = self.read.iter().position(|it| it.question.id == *id) else {
            return;
        };
        self.read.remove(at);
        let before = at.checked_sub(1).and_then(|at| self.read.get(at));
        let before = before.and_then(|it| match &it.question.id {
            ItemId::Question(id) => Some(id.clone()),
            ItemId::Terminal { .. } => None,
        });
        for place in [&mut self.older, &mut self.again] {
            if matches!((&*place, id), (Some(it), ItemId::Question(id)) if it == id) {
                place.clone_from(&before);
            }
        }
    }

    /// Puts what was told among what was read. It is as new as the log or newer.
    fn joins(&mut self) {
        // The daemon tells it for a while alone, and what was read stays.
        for told in &self.told {
            let mut read = self.read.iter_mut();
            if let Some(same) = read.find(|it| it.question.id == told.question.id) {
                *same = RowView::from(told.clone());
            }
        }
        self.rows = self.read.clone();
        if self.kept == Kept::Kept {
            for told in &self.told {
                let at = told.ended.at;
                let row = RowView::from(told.clone());
                let mut rows = self.rows.iter_mut();
                if let Some(same) = rows.find(|it| it.question.id == row.question.id) {
                    *same = row;
                    continue;
                }
                let is_not_after = |it: &RowView| ended_at(it).is_some_and(|it| it <= at);
                match self.rows.iter().position(is_not_after) {
                    Some(place) => self.rows.insert(place, row),
                    // It is among the older ones, which are read as a whole.
                    None if self.older.is_some() && !self.read.is_empty() => {}
                    None => self.rows.push(row),
                }
            }
        }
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
        self.asked_of = AskedOf::TheOneThatRuns;
        Some(read)
    }

    /// Takes what came of `read`, and says what to read next.
    pub(crate) fn said(&mut self, read: &ReadLog, said: LogSaid) -> Option<ReadLog> {
        if self.on_the_way.as_ref() != Some(read) {
            return None;
        }
        self.on_the_way = None;
        match (self.asked_of, &read.before) {
            (AskedOf::TheOneThatRuns, _) => {}
            (AskedOf::AnEarlierOne, None) => return self.read_the_last(),
            (AskedOf::AnEarlierOne, Some(_)) => return self.asks(read.clone()),
        }
        self.not_read = None;
        match said {
            LogSaid::Page(page) => {
                self.kept = Kept::Kept;
                self.take(read, page);
                self.joins();
            }
            LogSaid::NotServed => {
                *self = Self {
                    kept: Kept::NotYet,
                    told: std::mem::take(&mut self.told),
                    ..Self::default()
                };
                return None;
            }
            LogSaid::NotInIt => {
                // The place was moved when that question was deleted.
                self.older.take_if(|it| read.before.as_ref() == Some(it));
                self.is_behind = true;
            }
            LogSaid::NotRead { reason } => {
                self.not_read = Some(reason);
                // The next time it is tried from the first ones.
                self.was_not_told |= read.before.is_some() && read.before != self.older;
                // What ended meanwhile is read all the same.
                return self.is_behind.then(|| self.read_the_last()).flatten();
            }
        }
        if self.is_behind {
            return self.read_the_last();
        }
        if let Some(before) = self.again.take() {
            return self.asks(ReadLog {
                before: Some(before),
            });
        }
        // A part of which nothing can be read has no row that leads further.
        match self.read.is_empty() {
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
        if read.before.is_some() && read.before != self.older {
            self.unreadable.extend(unreadable);
            self.take_out_what_is_gone(read, &rows, page.older.as_ref());
            self.take_again(rows, page.older);
            return;
        }
        let is_new = |row: &RowView| rows.iter().any(|it| it.question.id == row.question.id);
        if read.before.is_some() {
            self.read.retain(|it| !is_new(it));
            self.read.extend(rows);
            self.unreadable.extend(unreadable);
            self.older = page.older;
            return;
        }
        // What I read before of the older ones stays, when nothing is missing between them.
        let last = rows.last().map(|it| &it.question.id);
        let joins = self
            .read
            .iter()
            .position(|it| Some(&it.question.id) == last);
        match joins {
            Some(joins) => {
                let mut older = self.read.split_off(joins + 1);
                older.retain(|it| !is_new(it));
                match older.is_empty() {
                    true => self.older = page.older,
                    false if self.was_not_told => self.again = page.older,
                    false => {}
                }
                self.read = rows;
                self.read.extend(older);
                self.unreadable.extend(unreadable);
            }
            None => {
                self.read = rows;
                self.unreadable = unreadable.collect();
                self.older = page.older;
            }
        }
        self.was_not_told = false;
    }

    /// Of the part that `read` asked for again, what is not in it any more was deleted while nobody told me.
    fn take_out_what_is_gone(
        &mut self,
        read: &ReadLog,
        rows: &[RowView],
        older: Option<&QuestionId>,
    ) {
        let place = |id: &ItemId| self.read.iter().position(|it| it.question.id == *id);
        let Some(from) = read
            .before
            .clone()
            .and_then(|it| place(&ItemId::Question(it)))
        else {
            return;
        };
        let last = rows.last().and_then(ended_at);
        // The part says nothing of what ended before its last one, unless nothing is older.
        let is_of_it = |row: &RowView| match (older, last) {
            (None, _) => true,
            (Some(_), Some(last)) => ended_at(row).is_some_and(|it| it > last),
            (Some(_), None) => false,
        };
        let is_in_it = |row: &RowView| rows.iter().any(|it| it.question.id == row.question.id);
        let gone = self.read.iter().skip(from + 1);
        let gone = gone.filter(|it| is_of_it(it) && !is_in_it(it));
        let gone: Vec<_> = gone.map(|it| it.question.id.clone()).collect();
        gone.iter().for_each(|it| self.takes_out(it));
    }

    /// These were read before. Each stays in its place, as it is now, up to the last one that I read.
    fn take_again(&mut self, rows: Vec<RowView>, older: Option<QuestionId>) {
        for row in rows {
            let mut read = self.read.iter_mut();
            if let Some(same) = read.find(|it| it.question.id == row.question.id) {
                *same = row;
                continue;
            }
            let is_before = |it: &RowView| ended_at(it) < ended_at(&row);
            match self.read.iter().position(is_before) {
                // It was deleted, and the next daemon has it again.
                Some(place) => self.read.insert(place, row),
                // The parts begin elsewhere now, so this one goes further than the last did.
                None => {
                    self.read.push(row);
                    self.older.clone_from(&older);
                }
            }
        }
        let last = self.read.last().map(|it| &it.question.id);
        let is_at_the_end = older.is_none()
            || self.older == older
            || older
                .as_ref()
                .is_some_and(|it| last == Some(&ItemId::Question(it.clone())));
        self.again = older.filter(|_| !is_at_the_end);
    }

    fn stays_at_a_row(&mut self) {
        let at = self.at.as_ref();
        if !self.rows.iter().any(|it| at == Some(&it.question.id)) {
            self.select_the_first();
        }
    }
}

fn ended_at(row: &RowView) -> Option<Timestamp> {
    match &row.is {
        RowIs::Decided(ended) => Some(ended.at),
        RowIs::Open { .. } | RowIs::Left => None,
    }
}
