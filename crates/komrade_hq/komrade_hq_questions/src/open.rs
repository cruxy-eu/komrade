//! What the screen lists of the open questions while I am there. No row moves then: what is over stays where it is, and
//! what comes joins at the end.

use std::cmp::Ordering;

use crate::answers::{AnswerIs, MyAnswer, MyAnswers};

use crate::question::{ItemId, OpenQuestion, Standing};
use crate::state::{RowIs, RowView, Section};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct OpenRows {
    rows: Vec<RowView>,
    selected: Option<ItemId>,
    chosen: Chosen,
    /// How many I left for later, and how many of those have no row.
    later: usize,
    later_without_a_row: usize,
    /// Whether I went to the line that counts those without one.
    is_at_their_line: bool,
}

/// Who chose the row that I am at. One that nobody chose gives way to the first one while the rows are made anew.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Chosen {
    #[default]
    ByItself,
    ByMe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Toward {
    Next,
    Previous,
}

impl OpenRows {
    /// The rows in their order, as I come in.
    pub(crate) fn anew(&mut self, now: &[OpenQuestion], mine: &MyAnswers) {
        let is_here = |it: &&OpenQuestion| !is_for_later(it, mine);
        self.rows = in_order(now.iter().filter(is_here));
        self.take(mine);
        let is_there = self.at().is_some();
        if self.chosen == Chosen::ByItself || !is_there {
            self.selected = self.rows.first().map(|it| it.question.id.clone());
        }
        self.counts_the_later(now, mine);
    }

    fn counts_the_later(&mut self, now: &[OpenQuestion], mine: &MyAnswers) {
        let has_no_row = |it: &&OpenQuestion| {
            let mut rows = self.rows.iter();
            !rows.any(|row| row.question.id == it.question.id)
        };
        let later = now.iter().filter(|it| is_for_later(it, mine));
        self.later = later.clone().count();
        self.later_without_a_row = later.filter(has_no_row).count();
        self.is_at_their_line &= self.later_without_a_row > 0;
    }

    /// I went away: the next time I begin at the first row.
    pub(crate) fn leaves(&mut self) {
        self.chosen = Chosen::ByItself;
    }

    /// Takes in what is open `now`, and leaves every row where it is.
    pub(crate) fn go_on(&mut self, now: &[OpenQuestion], mine: &MyAnswers) {
        for row in &mut self.rows {
            match now.iter().find(|it| it.question.id == row.question.id) {
                Some(same) => {
                    let section = row.section;
                    *row = RowView {
                        section,
                        ..RowView::from(same)
                    };
                }
                None => row.is = RowIs::Left,
            }
        }
        let is_new = |it: &&OpenQuestion| {
            let mut rows = self.rows.iter();
            !rows.any(|row| row.question.id == it.question.id) && !is_for_later(it, mine)
        };
        let mut came = in_order(now.iter().filter(is_new));
        if !self.rows.is_empty() {
            for row in &mut came {
                row.section = Some(Section::CameSince);
            }
        }
        self.rows.extend(came);
        self.take(mine);
        self.counts_the_later(now, mine);
    }

    pub(crate) fn lets_go(&mut self, id: &ItemId) {
        if self.selected.as_ref() == Some(id) {
            self.go_to_the_next_open();
        }
        self.rows.retain(|it| it.question.id != *id);
    }

    pub(crate) fn take(&mut self, mine: &MyAnswers) {
        for row in &mut self.rows {
            row.mine = answer_to(&row.question.id, mine).cloned();
        }
    }

    /// Goes from the row that I am at to the next one that is open, or else to the first one, or to none.
    pub(crate) fn go_to_the_next_open(&mut self) {
        let place = self.place();
        let (before, after) = self.rows.split_at(place);
        let mut others = after.iter().skip(1).chain(before);
        let next = others.find(|it| it.is_open());
        self.selected = next.map(|it| it.question.id.clone());
        self.is_at_their_line = false;
        self.chosen = Chosen::ByMe;
    }

    pub(crate) fn go(&mut self, toward: Toward) {
        let is_at_the_last = self.at().map_or(0, |at| at + 1) == self.rows.len();
        match toward {
            Toward::Next if self.is_at_their_line => {}
            Toward::Next if self.later_without_a_row > 0 && is_at_the_last => {
                self.selected = None;
                self.is_at_their_line = true;
            }
            Toward::Next | Toward::Previous => {
                go(&self.rows, &mut self.selected, toward);
                self.is_at_their_line &= self.selected.is_none();
            }
        }
        self.chosen = Chosen::ByMe;
    }

    pub(crate) fn select(&mut self, id: &ItemId) {
        if self.rows.iter().any(|it| it.question.id == *id) {
            self.selected = Some(id.clone());
            self.is_at_their_line = false;
            self.chosen = Chosen::ByMe;
        }
    }

    /// Goes one question on or back in the Briefing, and says whether there was one. After the last one is the silence,
    /// once none is open.
    pub(crate) fn step(&mut self, toward: Toward) -> bool {
        let to = match (self.at(), toward) {
            (Some(at), Toward::Next) => at + 1,
            (Some(at), Toward::Previous) if at > 0 => at - 1,
            (Some(_), Toward::Previous) | (None, Toward::Next) => return false,
            (None, Toward::Previous) if !self.rows.is_empty() => self.rows.len() - 1,
            (None, Toward::Previous) => return false,
        };
        let is_open = self.rows.iter().any(RowView::is_open);
        match self.rows.get(to) {
            Some(row) => self.selected = Some(row.question.id.clone()),
            None if is_open => return false,
            None => self.selected = None,
        }
        self.chosen = Chosen::ByMe;
        true
    }

    /// Where the selected one is among them. The silence is after the last one.
    pub(crate) fn place(&self) -> usize {
        self.at().unwrap_or(self.rows.len())
    }

    /// Goes to the first row that is open.
    pub(crate) fn go_to_the_first(&mut self) {
        let open = self.rows.iter().find(|it| it.is_open());
        if let Some(id) = open.map(|it| it.question.id.clone()) {
            self.select(&id);
        }
    }

    fn at(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.rows.iter().position(|it| it.question.id == *selected)
    }

    pub(crate) fn later(&self) -> usize {
        self.later
    }

    pub(crate) fn later_without_a_row(&self) -> usize {
        self.later_without_a_row
    }

    /// Whether I am where those for later can be had back. It is no silence as long as there are any.
    pub(crate) fn is_at_later(&self) -> bool {
        let nothing_is_open = !self.rows.iter().any(RowView::is_open);
        let is_at_none = self.selected.is_none() && self.later > 0;
        is_at_none && (self.is_at_their_line || nothing_is_open)
    }

    pub(crate) fn selected(&self) -> Option<&ItemId> {
        self.selected.as_ref()
    }

    pub(crate) fn rows(&self) -> &[RowView] {
        &self.rows
    }
}

fn answer_to<'a>(id: &ItemId, mine: &'a MyAnswers) -> Option<&'a MyAnswer> {
    match id {
        ItemId::Question(question) => mine.to(question),
        ItemId::Terminal { .. } => None,
    }
}

fn is_for_later(it: &OpenQuestion, mine: &MyAnswers) -> bool {
    let answer = answer_to(&it.question.id, mine);
    answer.is_some_and(|it| matches!(it.is, AnswerIs::Later { .. }))
}

/// Moves `selected` one row on or back, and to the first or the last one when it is at none.
pub(crate) fn go(rows: &[RowView], selected: &mut Option<ItemId>, toward: Toward) {
    let is_it = |row: &RowView| selected.as_ref() == Some(&row.question.id);
    let to = match (rows.iter().position(is_it), toward) {
        (Some(at), Toward::Next) => at + 1,
        (Some(at), Toward::Previous) => at.saturating_sub(1),
        (None, Toward::Next) => 0,
        (None, Toward::Previous) => rows.len().saturating_sub(1),
    };
    if let Some(row) = rows.get(to) {
        *selected = Some(row.question.id.clone());
    }
}

fn in_order<'a>(questions: impl Iterator<Item = &'a OpenQuestion>) -> Vec<RowView> {
    let mut questions: Vec<_> = questions.collect();
    questions.sort_by(|one, other| compare(one, other));
    questions.into_iter().map(RowView::from).collect()
}

/// What holds something up is first, and in each group who stands still longest.
fn compare(one: &OpenQuestion, other: &OpenQuestion) -> Ordering {
    let weighs = |it: &OpenQuestion| match it.standing {
        Standing::StandsStill { since } => (Section::of(it), 0, since),
        Standing::WorksOn => (Section::of(it), 1, it.question.asked_at),
        Standing::NotKnown => (Section::of(it), 2, it.question.asked_at),
    };
    let by_weight = weighs(one).cmp(&weighs(other));
    by_weight.then_with(|| one.question.id.compare(&other.question.id))
}
