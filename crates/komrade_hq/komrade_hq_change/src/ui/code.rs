//! The diff of one file as the lines that are drawn, each with the colours of its syntax.
//!
//! The state lays a diff out, and [`komrade_hq_code`] colours it: colouring is drawing, and decides nothing.
//! A diff has pieces of a file and never the whole of it, so each side is read as the lines the diff has of it, one piece
//! after the other.

use std::rc::Rc;

use gpui::SharedString;
use komrade_hq_code::{Colours, colours_of};
use komrade_hq_theme::Theme;
use komrade_review_diff::LineKind;

use crate::view::{CodeCell, CodeRow, DiffKey, DiffView, Syntax};
use crate::words;

/// One diff, ready to draw.
pub(super) struct Painted {
    /// The key of the diff this was made of: a diff under another key is painted anew.
    of: DiffKey,
    lines: Rc<[PaintedLine]>,
}

/// One line of a painted diff. Every line is as high as every other.
pub(super) enum PaintedLine {
    /// The header of a hunk: over one column, and over each of two.
    Hunk {
        both: SharedString,
        old: SharedString,
        new: SharedString,
    },
    Code {
        old: Option<PaintedCell>,
        new: Option<PaintedCell>,
    },
}

/// One line of code on one side of a row.
pub(super) struct PaintedCell {
    pub(super) number: u32,
    pub(super) kind: LineKind,
    /// Whether the line is new since my last look.
    pub(super) unseen: bool,
    pub(super) text: SharedString,
    pub(super) colours: Colours,
}

impl Painted {
    pub(super) fn of(diff: &DiffView, theme: &Theme) -> Self {
        let cells = |side: fn(&CodeRow) -> Option<&CodeCell>| {
            diff.hunks
                .iter()
                .flat_map(|hunk| &hunk.rows)
                .filter_map(side)
                .map(|cell| &*cell.text)
                .collect::<Vec<&str>>()
        };
        let path = diff.head.path.as_str();
        // A side that is not read has no colours to hand out, and each of its lines is drawn in one.
        let colours = |side: fn(&CodeRow) -> Option<&CodeCell>| match diff.head.syntax {
            Syntax::Coloured => colours_of(path, &cells(side), theme),
            Syntax::Plain => Vec::new(),
        };
        let mut old = colours(|row| row.old.as_ref()).into_iter();
        let mut new = colours(|row| row.new.as_ref()).into_iter();
        let paint = |cell: &CodeCell, colours: Option<Colours>| PaintedCell {
            number: cell.number,
            kind: cell.kind,
            unseen: cell.unseen,
            text: SharedString::from(&cell.text),
            colours: colours.unwrap_or_default(),
        };
        let mut lines = Vec::new();
        for hunk in &diff.hunks {
            lines.push(PaintedLine::Hunk {
                both: words::hunk(hunk).into(),
                old: words::hunk_old(hunk).into(),
                new: words::hunk_new(hunk).into(),
            });
            for row in &hunk.rows {
                lines.push(PaintedLine::Code {
                    old: row.old.as_ref().map(|cell| paint(cell, old.next())),
                    new: row.new.as_ref().map(|cell| paint(cell, new.next())),
                });
            }
        }
        Self {
            of: diff.key,
            lines: lines.into(),
        }
    }

    /// A file with no lines to paint.
    pub(super) fn none() -> Self {
        Self {
            of: DiffKey::default(),
            lines: Rc::from([]),
        }
    }

    /// Whether this is `diff`, painted.
    pub(super) fn is_of(&self, diff: &DiffView) -> bool {
        self.of == diff.key
    }

    pub(super) fn lines(&self) -> Rc<[PaintedLine]> {
        Rc::clone(&self.lines)
    }
}

#[cfg(test)]
mod tests {
    use gpui::Hsla;
    use komrade_hq_shell::FilePath;
    use komrade_review_diff::{FileStatus, Layout, LineRange};

    use crate::since::FileStands;
    use crate::view::{Extent, FileHead, Fold, Gutter, HunkView};

    use super::*;

    /// The look of the mockup, on a machine with none of its fonts: a colour does not depend on one.
    fn theme() -> Theme {
        Theme::of_the_mockup(&[])
    }

    /// The colour of `part` of `line`, when exactly that part has one.
    fn colour_of(part: &str, line: &str, colours: &Colours) -> Option<Hsla> {
        let start = line.find(part).expect("the part is in the line");
        let part = start..start + part.len();
        colours
            .iter()
            .find(|(range, _)| *range == part)
            .and_then(|(_, style)| style.color)
    }

    fn cell(number: u32, kind: LineKind, text: &str) -> CodeCell {
        CodeCell {
            number,
            kind,
            unseen: false,
            text: text.into(),
        }
    }

    #[test]
    fn a_painted_diff_has_the_header_of_each_hunk_and_then_its_rows_with_their_colours() {
        let theme = theme();
        let unchanged = "fn greeting() -> String {";
        let removed = "    \"hello\".to_owned()";
        let added = "    \"good morning\".to_owned()";
        let diff = DiffView {
            key: DiffKey(1),
            head: FileHead {
                path: FilePath::new("src/greeting.rs"),
                path_in_repository: FilePath::new("src/greeting.rs"),
                status: FileStatus::Modified,
                added: 1,
                removed: 1,
                binary: false,
                generated: false,
                fold: Fold::Expanded,
                extent: Extent::Changes,
                syntax: Syntax::Coloured,
                gutter: Gutter {
                    old: Some(1),
                    new: Some(1),
                },
                stands: FileStands::default(),
                nth: None,
            },
            layout: Layout::Split,
            hunks: vec![HunkView {
                old: LineRange { start: 1, count: 2 },
                new: LineRange { start: 1, count: 2 },
                section: String::new(),
                rows: vec![
                    CodeRow {
                        old: Some(cell(1, LineKind::Context, unchanged)),
                        new: Some(cell(1, LineKind::Context, unchanged)),
                    },
                    CodeRow {
                        old: Some(cell(2, LineKind::Removed, removed)),
                        new: Some(cell(2, LineKind::Added, added)),
                    },
                ],
            }],
        };

        let painted = Painted::of(&diff, &theme);

        assert!(painted.is_of(&diff));
        let too_long = DiffView {
            key: DiffKey(2),
            head: FileHead {
                syntax: Syntax::Plain,
                ..diff.head.clone()
            },
            ..diff.clone()
        };
        assert!(!painted.is_of(&too_long));
        let plain = Painted::of(&too_long, &theme);
        let has_colours = |line: &PaintedLine| match line {
            PaintedLine::Hunk { .. } => false,
            PaintedLine::Code { old, new } => [old, new]
                .into_iter()
                .flatten()
                .any(|cell| !cell.colours.is_empty()),
        };
        assert_eq!(plain.lines().len(), painted.lines().len());
        assert!(!plain.lines().iter().any(has_colours));
        let lines = painted.lines();
        let [
            PaintedLine::Hunk { both, old, new },
            PaintedLine::Code {
                old: Some(old_unchanged),
                new: Some(new_unchanged),
            },
            PaintedLine::Code {
                old: Some(old_changed),
                new: Some(new_changed),
            },
        ] = &lines[..]
        else {
            panic!("a header and two rows with both sides");
        };
        assert_eq!(
            [both.as_ref(), old.as_ref(), new.as_ref()],
            ["@@ -1,2 +1,2 @@", "@@ -1,2 @@", "@@ +1,2 @@"]
        );
        for side in [old_unchanged, new_unchanged] {
            assert_eq!(side.text.as_ref(), unchanged);
            assert_eq!(
                colour_of("fn", unchanged, &side.colours),
                Some(theme.syntax_keyword)
            );
        }
        assert_eq!(
            colour_of("\"hello\"", removed, &old_changed.colours),
            Some(theme.syntax_string)
        );
        assert_eq!(
            colour_of("\"good morning\"", added, &new_changed.colours),
            Some(theme.syntax_string)
        );
    }
}
