//! The overview as rows, one under the other: whoever draws it asks for a row by its number, so that only those in sight
//! are drawn.

use super::{CheckLine, ChecksSaid, Notice, OverviewView, Passed, Place, SaidView};

/// A part of the overview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Stack,
    Checks,
    Description,
    Timeline,
}

/// One row of the overview. The number in it is its place among those of its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    StackHead,
    StackChange(usize),
    ChecksHead,
    /// One that failed or still runs.
    Check(usize),
    /// The line of the checks that passed.
    Passed,
    PassedCheck(usize),
    /// Why there is nothing of the forge, in the place of that.
    WhyNothing,
    DescriptionHead,
    /// A block of the description.
    Description(usize),
    /// That the description goes on, on the forge.
    DescriptionGoesOn,
    TimelineHead,
    Entry(usize),
    /// How many entries there are besides.
    LeftOut,
    Opened,
}

impl OverviewView {
    /// The rows of `parts`, in that order. A part that has nothing to say has none.
    pub fn rows(&self, parts: &[Part]) -> Vec<Row> {
        let mut rows = Vec::new();
        for part in parts {
            match (part, &self.said) {
                (Part::Stack, _) => {
                    if let Some(stack) = &self.stack {
                        rows.push(Row::StackHead);
                        rows.extend((0..stack.changes.len()).map(Row::StackChange));
                    }
                }
                (Part::Checks, Some(said)) => checks(said, &mut rows),
                (Part::Description, Some(SaidView { said, .. })) => {
                    let blocks = said.description.blocks().len();
                    if blocks > 0 {
                        rows.push(Row::DescriptionHead);
                        rows.extend((0..blocks).map(Row::Description));
                        let goes_on = super::words::cut(said.description.shown);
                        rows.extend(goes_on.map(|_| Row::DescriptionGoesOn));
                    }
                }
                (Part::Timeline, Some(SaidView { said, .. })) => {
                    rows.push(Row::TimelineHead);
                    rows.extend((0..said.entries.len()).map(Row::Entry));
                    rows.extend((said.entries_left_out > 0).then_some(Row::LeftOut));
                    rows.push(Row::Opened);
                }
                (Part::Description, None) => {
                    // A forge that does not answer is said over everything.
                    let is_here =
                        matches!(&self.notice, Some(it) if !matches!(it, Notice::NotRead(_)));
                    rows.extend(is_here.then_some(Row::WhyNothing));
                }
                (Part::Checks | Part::Timeline, None) => {}
            }
        }
        rows
    }

    /// The check that failed or still runs at `nth`.
    pub fn open_check(&self, nth: usize) -> Option<&CheckLine> {
        match &self.said.as_ref()?.said.checks {
            ChecksSaid::Known { open, .. } => open.get(nth),
            ChecksSaid::NotSaid => None,
        }
    }

    /// The check that passed at `nth`.
    pub fn passed_check(&self, nth: usize) -> Option<&CheckLine> {
        match &self.said.as_ref()?.said.checks {
            ChecksSaid::Known { passed, .. } => passed.get(nth),
            ChecksSaid::NotSaid => None,
        }
    }

    /// The place that I am at in `row`, or nothing when it is only read.
    pub fn place_of(&self, row: Row) -> Option<Place> {
        let said = || self.said.as_ref().map(|it| &it.said);
        match row {
            Row::StackHead => Some(Place::Stack),
            Row::Check(nth) => Some(self.open_check(nth)?.place()),
            Row::PassedCheck(nth) => Some(self.passed_check(nth)?.place()),
            Row::Passed => Some(Place::Passed),
            Row::DescriptionHead => Some(Place::Description),
            Row::Entry(nth) => {
                let entry = said()?.entries.get(nth)?;
                Some(Place::Entry(entry.id.clone()))
            }
            Row::Opened => Some(Place::Entry(said()?.opened.id.clone())),
            Row::StackChange(nth) => self.stack.as_ref()?.changes.get(nth)?.place(),
            Row::ChecksHead
            | Row::WhyNothing
            | Row::Description(_)
            | Row::DescriptionGoesOn
            | Row::TimelineHead
            | Row::LeftOut => None,
        }
    }
}

fn checks(said: &SaidView, rows: &mut Vec<Row>) {
    rows.push(Row::ChecksHead);
    let ChecksSaid::Known { open, passed, .. } = &said.said.checks else {
        return;
    };
    rows.extend((0..open.len()).map(Row::Check));
    if !passed.is_empty() {
        rows.push(Row::Passed);
    }
    if said.passed == Passed::Listed {
        rows.extend((0..passed.len()).map(Row::PassedCheck));
    }
}
