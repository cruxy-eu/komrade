//! What I do with the answers on the code.

use komrade_hq_shell::ChangeRef;

use super::{ChangeCommand, ChangeEvent, ChangeState};
use crate::answers::{AnswerCommand, meet, under_the_line};
use crate::stamps::StampView;
use crate::view::ChangeView;

impl ChangeState {
    pub(super) fn run_on_an_answer(&mut self, command: AnswerCommand) -> Option<ChangeEvent> {
        match command {
            AnswerCommand::Open => {
                let (change, number) = self.next_answer_here()?;
                self.open_the_answer(&change, number);
            }
            AnswerCommand::Toggle { change, number } => {
                let is_open = self.open_answer() == Some((&change, number));
                self.stamping.keep_the_words();
                self.choose(&change, number);
                match is_open {
                    true => self.close_the_answer(),
                    false => self.open_the_answer(&change, number),
                }
            }
            AnswerCommand::Close => self.close_the_answer(),
            AnswerCommand::OpenPage { page } => return Some(ChangeEvent::PageOpened { page }),
        }
        None
    }

    /// Opens what was said under the stamp `number` of `change`, and brings that in sight. Without anything it does nothing.
    pub(super) fn open_the_answer(&mut self, change: &ChangeRef, number: u32) {
        let ChangeView::Files(files) = &self.view else {
            return;
        };
        let mut stamps = files.stamps.iter();
        let is_it = |it: &&StampView| it.change == *change && it.number == number;
        let Some(stamp) = stamps.find(is_it).filter(|it| it.talk.is_there()) else {
            return;
        };
        let Some(under) = under_the_line(files, change, &stamp.path, &stamp.place) else {
            return;
        };
        self.stamping.open_the_answer(change, number);
        self.stamping.acts_on(under.row);
    }

    /// Closes what is open, and leaves its line in sight.
    fn close_the_answer(&mut self) {
        if let ChangeView::Files(files) = &self.view
            && let Some(answer) = &files.answer
        {
            let row = answer.under.row;
            self.stamping.acts_on(row);
        }
        self.stamping.close_the_answer();
    }

    /// The stamp whose answer is open in the code that I see.
    fn open_answer(&self) -> Option<(&ChangeRef, u32)> {
        let ChangeView::Files(files) = &self.view else {
            return None;
        };
        let answer = files.answer.as_ref()?;
        Some((&answer.change, answer.number))
    }

    /// The stamps with an answer on the line that I marked, or on what I selected: first the one on exactly that, and then
    /// the smaller ones.
    fn answers_here(&self) -> Vec<(ChangeRef, u32)> {
        let (ChangeView::Files(files), Ok(there)) = (&self.view, self.there()) else {
            return Vec::new();
        };
        let at = &there.at;
        let stamps = files.stamps.iter().filter(|it| {
            it.talk.is_there()
                && (&it.change, &it.path) == (&at.change, &at.path)
                && meet(&it.place, &at.place)
        });
        let mut stamps: Vec<&StampView> = stamps.collect();
        stamps.sort_by_key(|it| (it.place != at.place, it.size(), it.number));
        let named = stamps.into_iter().map(|it| (it.change.clone(), it.number));
        named.collect()
    }

    /// The one that `⏎` opens: the one after that which is open, and after the last one the first.
    fn next_answer_here(&self) -> Option<(ChangeRef, u32)> {
        let here = self.answers_here();
        let open = self.open_answer();
        let is_open = |it: &(ChangeRef, u32)| open == Some((&it.0, it.1));
        let next = here.iter().position(is_open).map_or(0, |at| at + 1);
        here.get(next).or(here.first()).cloned()
    }

    /// Whether an answer is where I am in the code, for `⏎` to open.
    pub(crate) fn has_an_answer_here(&self) -> bool {
        self.code_is_in_front() && self.next_answer_here().is_some()
    }

    /// What `key` does with an answer. `esc` closes the one that is open, unless I marked another line since: then it ends
    /// that first.
    pub(super) fn on_an_answer(&self, key: &str) -> Option<ChangeCommand> {
        if !self.code_is_in_front() || self.stamping.is_listed() {
            return None;
        }
        let command = match key {
            "enter" if self.has_an_answer_here() => AnswerCommand::Open,
            "escape" => {
                let (change, number) = self.open_answer()?;
                let is_here = |it: &(ChangeRef, u32)| (&it.0, it.1) == (change, number);
                let i_am_elsewhere =
                    self.selected().is_some() && !self.answers_here().iter().any(is_here);
                if i_am_elsewhere {
                    return None;
                }
                AnswerCommand::Close
            }
            _ => return None,
        };
        Some(ChangeCommand::Answer(command))
    }
}
