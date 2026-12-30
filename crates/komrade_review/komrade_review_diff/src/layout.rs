//! A hunk laid out as the rows a screen draws: in one column, or in two.

use crate::patch::{Hunk, Line, LineKind};

/// How a hunk is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// One column: every line of the hunk on a row of its own, in the order of the patch.
    Unified,
    /// Two columns: the old file on the left and the new one on the right, with a removed line next to the line
    /// that replaced it.
    Split,
}

/// One row of a hunk that is laid out: what it shows of the old file, and of the new one.
///
/// A line that did not change is on both sides, under the number it has in each file.
/// In one column, a row has one side for a line that changed.
/// In two columns, a row has a removed line and the added line that replaced it, or one of them next to nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row<'a> {
    pub old: Option<Cell<'a>>,
    pub new: Option<Cell<'a>>,
}

/// One line on one side of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell<'a> {
    /// The number of the line in the file of its side, counted from 1.
    pub number: u32,
    pub kind: LineKind,
    pub text: &'a str,
}

impl Hunk {
    /// The rows of the hunk in `layout`, from its first line to its last.
    pub fn laid_out(&self, layout: Layout) -> Vec<Row<'_>> {
        let mut rows = Vec::new();
        let mut removed = Vec::new();
        let mut added = Vec::new();
        for (line, old, new) in self.numbered() {
            let cell = |number| Cell {
                number,
                kind: line.kind,
                text: &line.text,
            };
            match (line.kind, layout) {
                (LineKind::Context, _) => {
                    rows.extend(side_by_side(&mut removed, &mut added));
                    rows.push(Row {
                        old: Some(cell(old)),
                        new: Some(cell(new)),
                    });
                }
                (LineKind::Removed, Layout::Split) => removed.push(cell(old)),
                (LineKind::Added, Layout::Split) => added.push(cell(new)),
                (LineKind::Removed, Layout::Unified) => rows.push(Row {
                    old: Some(cell(old)),
                    new: None,
                }),
                (LineKind::Added, Layout::Unified) => rows.push(Row {
                    old: None,
                    new: Some(cell(new)),
                }),
            }
        }
        rows.extend(side_by_side(&mut removed, &mut added));
        rows
    }

    /// How many rows [`laid_out`](Self::laid_out) gives in `layout`, counted without laying the hunk out.
    pub fn row_count(&self, layout: Layout) -> usize {
        if layout == Layout::Unified {
            return self.lines().len();
        }
        let (mut rows, mut removed, mut added) = (0, 0, 0);
        for line in self.lines() {
            match line.kind {
                LineKind::Context => {
                    rows += removed.max(added) + 1;
                    (removed, added) = (0, 0);
                }
                LineKind::Removed => removed += 1,
                LineKind::Added => added += 1,
            }
        }
        rows + removed.max(added)
    }

    /// Every line with the number it has, or would have, in the old file and in the new one.
    pub(crate) fn numbered(&self) -> impl Iterator<Item = (&Line, u32, u32)> {
        let (mut old, mut new) = (self.old_lines().start, self.new_lines().start);
        self.lines().iter().map(move |line| {
            let numbers = (line, old, new);
            match line.kind {
                LineKind::Context => {
                    old += 1;
                    new += 1;
                }
                LineKind::Removed => old += 1,
                LineKind::Added => new += 1,
            }
            numbers
        })
    }
}

/// The rows of one run of changed lines in two columns: the first removed line next to the first added one, and so
/// on, until the longer side is next to nothing. It leaves both sides empty.
fn side_by_side<'a>(removed: &mut Vec<Cell<'a>>, added: &mut Vec<Cell<'a>>) -> Vec<Row<'a>> {
    let mut left = removed.drain(..);
    let mut right = added.drain(..);
    let mut rows = Vec::new();
    loop {
        match (left.next(), right.next()) {
            (None, None) => return rows,
            (old, new) => rows.push(Row { old, new }),
        }
    }
}
