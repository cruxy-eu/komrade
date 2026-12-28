use std::io::{self, Write};

/// Return the visible (display) width of a string, stripping ANSI escape sequences.
fn visible_width(s: &str) -> usize {
    let mut width = 0;
    let mut in_escape = false;
    for c in s.chars() {
        if in_escape {
            if c.is_ascii_alphabetic() {
                in_escape = false;
            }
        } else if c == '\x1b' {
            in_escape = true;
        } else {
            width += 1;
        }
    }
    width
}

/// Simple table formatter with aligned columns
pub struct Table {
    pub(super) headers: Vec<String>,
    pub(crate) rows: Vec<Vec<String>>,
}

impl Table {
    pub fn new() -> Self {
        Self {
            headers: Vec::new(),
            rows: Vec::new(),
        }
    }

    pub fn headers(mut self, headers: Vec<&str>) -> Self {
        self.headers = headers.into_iter().map(String::from).collect();
        self
    }

    pub fn row(mut self, row: Vec<String>) -> Self {
        self.rows.push(row);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Print table with headers to stderr and rows to stdout (fzf compatible)
    pub fn print(&self) {
        if self.rows.is_empty() {
            return;
        }

        let col_count = self.rows.first().map(|r| r.len()).unwrap_or(0);
        let widths: Vec<usize> = (0..col_count)
            .map(|i| {
                let header_width = self.headers.get(i).map(|h| h.len()).unwrap_or(0);
                let max_row_width = self
                    .rows
                    .iter()
                    .map(|r| r.get(i).map(|c| visible_width(c)).unwrap_or(0))
                    .max()
                    .unwrap_or(0);
                header_width.max(max_row_width)
            })
            .collect();

        // Print headers to stderr
        if !self.headers.is_empty() {
            let header_line: Vec<String> = self
                .headers
                .iter()
                .enumerate()
                .map(|(i, h)| format!("{:<width$}", h, width = widths.get(i).unwrap_or(&0)))
                .collect();
            let _ = writeln!(io::stderr(), "{}", header_line.join("  "));
        }

        // Print rows to stdout
        for row in &self.rows {
            let formatted: Vec<String> = row
                .iter()
                .enumerate()
                .map(|(i, cell)| {
                    let target = *widths.get(i).unwrap_or(&0);
                    let padding = target.saturating_sub(visible_width(cell));
                    format!("{}{}", cell, " ".repeat(padding))
                })
                .collect();
            // Spaces up to the widest cell could go on past the edge of a terminal.
            println!("{}", formatted.join("  ").trim_end());
        }
    }
}
