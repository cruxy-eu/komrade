//! What the view of a change says in words: why it shows no files, how many it has, and what a diff is headed by.

use komrade_review_diff::{FileStatus, LineRange};

use crate::view::{ChangeView, DiffView, HIGHLIGHTED_UP_TO_LINES, HunkView, Syntax};

/// What the window says where the files of the shown row would be, when it has none to show: a line, and a
/// quieter one under it. Nothing while it shows files.
pub fn no_files(change: &ChangeView) -> Option<(&'static str, &'static str)> {
    match change {
        ChangeView::Files(_) => None,
        ChangeView::NoSelection => Some(("Nothing selected", "J and K move through the inbox.")),
        ChangeView::NoPullRequest => Some((
            "No pull request",
            "This row has no pull request, so there is no change to show.",
        )),
        ChangeView::Waiting => Some((
            "No diff yet",
            "Review does not say yet what a change does to its files.",
        )),
        ChangeView::Unreadable => Some(("No diff", "What review said of this change is no patch.")),
    }
}

/// How many files a change has: `1 file`, `14 files`.
pub fn files(count: usize) -> String {
    match count {
        1 => "1 file".to_owned(),
        count => format!("{count} files"),
    }
}

/// How many lines are added: `+86`.
pub fn added(lines: u32) -> String {
    format!("+{lines}")
}

/// How many lines are removed: `−12`.
pub fn removed(lines: u32) -> String {
    format!("−{lines}")
}

/// What became of a file, for one that is not where and what it was: `new`, `deleted`, `moved from src/a.rs`.
pub fn file_status(status: &FileStatus) -> Option<String> {
    match status {
        FileStatus::Modified => None,
        FileStatus::Added => Some("new".to_owned()),
        FileStatus::Deleted => Some("deleted".to_owned()),
        FileStatus::Renamed { from } => Some(format!("moved from {from}")),
        FileStatus::Copied { from } => Some(format!("copied from {from}")),
    }
}

/// What the window says where the lines of a collapsed file would be: a line, and a quieter one under it.
pub fn collapsed(diff: &DiffView) -> (&'static str, &'static str) {
    if diff.generated {
        (
            "Generated file",
            "A lockfile or a generated file starts collapsed. X or a click shows its lines.",
        )
    } else {
        ("Collapsed", "X or a click shows its lines.")
    }
}

/// What the head of a diff says of the file beyond what became of it: that a tool wrote it, and that it is too
/// long for the colours of its syntax.
pub fn remarks(diff: &DiffView) -> Vec<String> {
    let generated = diff.generated.then(|| "generated".to_owned());
    let plain = (diff.syntax == Syntax::Plain)
        .then(|| format!("no colours over {HIGHLIGHTED_UP_TO_LINES} lines"));
    generated.into_iter().chain(plain).collect()
}

/// The header of a hunk in one column, as a patch writes it: `@@ -38,14 +38,32 @@ impl Stream`.
pub fn hunk(hunk: &HunkView) -> String {
    let (old, new) = (lines(hunk.old), lines(hunk.new));
    in_section(format!("@@ -{old} +{new} @@"), &hunk.section)
}

/// The header of a hunk over its old side, in two columns: `@@ -38,14 @@`.
pub fn hunk_old(hunk: &HunkView) -> String {
    format!("@@ -{} @@", lines(hunk.old))
}

/// The header of a hunk over its new side, in two columns: `@@ +38,32 @@ impl Stream`.
pub fn hunk_new(hunk: &HunkView) -> String {
    in_section(format!("@@ +{} @@", lines(hunk.new)), &hunk.section)
}

fn lines(range: LineRange) -> String {
    format!("{},{}", range.start, range.count)
}

fn in_section(header: String, section: &str) -> String {
    if section.is_empty() {
        header
    } else {
        format!("{header} {section}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_of_a_hunk_is_written_as_a_patch_writes_it_and_once_for_each_side() {
        let in_a_function = HunkView {
            old: LineRange {
                start: 38,
                count: 14,
            },
            new: LineRange {
                start: 38,
                count: 32,
            },
            section: "impl Stream".to_owned(),
            rows: Vec::new(),
        };

        assert_eq!(hunk(&in_a_function), "@@ -38,14 +38,32 @@ impl Stream");
        assert_eq!(hunk_old(&in_a_function), "@@ -38,14 @@");
        assert_eq!(hunk_new(&in_a_function), "@@ +38,32 @@ impl Stream");
    }

    #[test]
    fn the_header_of_a_hunk_that_is_in_nothing_ends_at_its_ranges() {
        let at_the_top = HunkView {
            old: LineRange { start: 1, count: 6 },
            new: LineRange { start: 1, count: 7 },
            section: String::new(),
            rows: Vec::new(),
        };

        assert_eq!(hunk(&at_the_top), "@@ -1,6 +1,7 @@");
        assert_eq!(hunk_new(&at_the_top), "@@ +1,7 @@");
    }

    #[test]
    fn files_and_their_lines_are_counted() {
        assert_eq!(files(1), "1 file");
        assert_eq!(files(14), "14 files");
        assert_eq!(added(86), "+86");
        assert_eq!(removed(12), "−12");
    }

    #[test]
    fn a_file_says_what_became_of_it_unless_it_is_where_and_what_it_was() {
        let from = || "src/hello.rs".to_owned();

        assert_eq!(file_status(&FileStatus::Modified), None);
        assert_eq!(file_status(&FileStatus::Added).as_deref(), Some("new"));
        assert_eq!(
            file_status(&FileStatus::Deleted).as_deref(),
            Some("deleted")
        );
        assert_eq!(
            file_status(&FileStatus::Renamed { from: from() }).as_deref(),
            Some("moved from src/hello.rs")
        );
        assert_eq!(
            file_status(&FileStatus::Copied { from: from() }).as_deref(),
            Some("copied from src/hello.rs")
        );
    }

    #[test]
    fn the_window_says_why_it_shows_no_files() {
        let said = [
            ChangeView::NoSelection,
            ChangeView::NoPullRequest,
            ChangeView::Waiting,
            ChangeView::Unreadable,
        ]
        .map(|change| no_files(&change).map(|(line, _)| line));

        assert_eq!(
            said,
            [
                Some("Nothing selected"),
                Some("No pull request"),
                Some("No diff yet"),
                Some("No diff"),
            ]
        );
    }
}
