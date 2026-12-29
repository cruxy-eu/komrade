//! What the screen lists of the open questions while I am there. No row moves then: what is over stays where it is, and
//! what comes joins at the end.

use std::cmp::Ordering;

use crate::question::{ItemId, OpenQuestion, Standing};
use crate::state::{RowIs, RowView};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct OpenRows {
    rows: Vec<RowView>,
    selected: Option<ItemId>,
    chosen: Chosen,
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
    pub(crate) fn anew(&mut self, now: &[OpenQuestion]) {
        self.rows = in_order(now.iter());
        let is_there = self.at().is_some();
        if self.chosen == Chosen::ByItself || !is_there {
            self.selected = self.rows.first().map(|it| it.question.id.clone());
        }
    }

    /// I went away: the next time I begin at the first row.
    pub(crate) fn leaves(&mut self) {
        self.chosen = Chosen::ByItself;
    }

    /// Takes in what is open `now`, and leaves every row where it is.
    pub(crate) fn go_on(&mut self, now: &[OpenQuestion]) {
        for row in &mut self.rows {
            match now.iter().find(|it| it.question.id == row.question.id) {
                Some(same) => *row = RowView::from(same),
                None => row.is = RowIs::Left,
            }
        }
        let is_new = |it: &&OpenQuestion| {
            let mut rows = self.rows.iter();
            !rows.any(|row| row.question.id == it.question.id)
        };
        let came = in_order(now.iter().filter(is_new));
        self.rows.extend(came);
    }

    pub(crate) fn go(&mut self, toward: Toward) {
        go(&self.rows, &mut self.selected, toward);
        self.chosen = Chosen::ByMe;
    }

    pub(crate) fn select(&mut self, id: &ItemId) {
        if self.rows.iter().any(|it| it.question.id == *id) {
            self.selected = Some(id.clone());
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

    pub(crate) fn selected(&self) -> Option<&ItemId> {
        self.selected.as_ref()
    }

    pub(crate) fn rows(&self) -> &[RowView] {
        &self.rows
    }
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

/// Who stands still longest is first.
fn compare(one: &OpenQuestion, other: &OpenQuestion) -> Ordering {
    let weighs = |it: &OpenQuestion| match it.standing {
        Standing::StandsStill { since } => (0, since),
        Standing::WorksOn => (1, it.question.asked_at),
        Standing::NotKnown => (2, it.question.asked_at),
    };
    let by_weight = weighs(one).cmp(&weighs(other));
    by_weight.then_with(|| one.question.id.compare(&other.question.id))
}
