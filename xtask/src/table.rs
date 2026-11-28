//! The tables of `crates.md`, as far as the checks read them.
//!
//! A table is its header row, a row of dashes, and the rows below, up to the first line that is not a row.
//! A cell names crates by their full names in backticks, and separates them with commas.

/// One row below a header.
pub struct Row<'a> {
    /// Its line in the text, counted from one.
    pub line: usize,
    pub cells: Vec<&'a str>,
}

/// The rows of every table whose header row is `header`.
pub fn rows<'a>(text: &'a str, header: &str) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    let mut in_table = false;
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line == header {
            in_table = true;
        } else if !line.starts_with('|') {
            in_table = false;
        } else if in_table && !line.starts_with("|---") {
            rows.push(Row {
                line: index + 1,
                cells: line.trim_matches('|').split('|').map(str::trim).collect(),
            });
        }
    }
    rows
}

/// The one crate that a cell names.
pub fn crate_name(cell: &str) -> Option<String> {
    let name = cell.strip_prefix('`')?.strip_suffix('`')?;
    (!name.is_empty() && !name.contains('`')).then(|| name.to_owned())
}

/// The crates that a cell names, or `None` when a part of it is not a crate in backticks.
pub fn crate_names(cell: &str) -> Option<Vec<String>> {
    cell.split(',')
        .map(|name| crate_name(name.trim()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\
| Crate | Holds |
|---|---|
| `komrade-kernel` | The shared kernel. |
| `komrade_review`, `komrade_review_diff` | Review. |
Prose ends the table.
| `komrade_desktop` | Not in a table. |

| Step | Crates |
|---|---|
| 1 | Another table. |
";

    #[test]
    fn the_rows_of_a_table_follow_its_header() {
        let rows = rows(TEXT, "| Crate | Holds |");

        let lines: Vec<usize> = rows.iter().map(|row| row.line).collect();
        assert_eq!(lines, [3, 4]);
        assert_eq!(
            rows[1].cells,
            ["`komrade_review`, `komrade_review_diff`", "Review."]
        );
    }

    #[test]
    fn a_crate_is_named_in_full() {
        assert_eq!(
            crate_name("`komrade-kernel`"),
            Some("komrade-kernel".to_owned())
        );
        assert_eq!(
            crate_name("`komrade_review`"),
            Some("komrade_review".to_owned())
        );
    }

    #[test]
    fn a_cell_names_several_crates() {
        assert_eq!(
            crate_names("`komrade_review`, `komrade-kernel`"),
            Some(vec![
                "komrade_review".to_owned(),
                "komrade-kernel".to_owned()
            ])
        );
    }

    #[test]
    fn a_name_outside_backticks_is_no_crate() {
        assert_eq!(crate_name("komrade_review"), None);
        assert_eq!(crate_name("``"), None);
        assert_eq!(crate_names("`komrade_review`, komrade-kernel"), None);
    }
}
