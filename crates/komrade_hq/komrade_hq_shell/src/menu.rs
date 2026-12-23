//! A menu that I search by typing: what I typed, and the line I am at.
//!
//! Whoever opens one holds it, says which lines it has and what choosing one does. Each line has a name of its own, so
//! I stay on it when the lines around it change.

/// The state of a menu that is open.
///
/// ```
/// use komrade_hq_shell::SearchMenu;
///
/// let mut menu = SearchMenu::searching(String::new(), &["one", "two"]);
/// assert_eq!(menu.at(&["one", "two"]), Some(0));
/// menu.step(1, &["one", "two"]);
/// assert_eq!(menu.at(&["zero", "one", "two"]), Some(2));
/// // The line I was at is gone, and I am at no other until I move or type.
/// assert_eq!(menu.at(&["zero", "one"]), None);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMenu {
    query: String,
    at: Option<String>,
}

impl SearchMenu {
    /// A menu that opens with `query` typed in its field, at the first of `lines`, the names of the lines that it leaves.
    pub fn searching(query: String, lines: &[&str]) -> Self {
        let at = lines.first().map(ToString::to_string);
        Self { query, at }
    }

    /// What I typed.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Searches for `query`, and goes to the first of `lines`, the names of the lines that it leaves.
    pub fn search(&mut self, query: String, lines: &[&str]) {
        *self = Self::searching(query, lines);
    }

    /// The place among `lines`, the names of the lines that the search leaves now, of the one I am at. None when it is
    /// not there any more: I chose no other, so I am at none until I move or type.
    pub fn at(&self, lines: &[&str]) -> Option<usize> {
        let mine = self.at.as_deref()?;
        lines.iter().position(|line| *line == mine)
    }

    /// Goes `by` lines further among `lines`, and stops at the ends. From no line, it goes to the first.
    pub fn step(&mut self, by: isize, lines: &[&str]) {
        let to = match self.at(lines) {
            Some(at) => at.saturating_add_signed(by).min(lines.len() - 1),
            None => 0,
        };
        self.at = lines.get(to).map(ToString::to_string);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stops_at_its_ends_and_a_search_starts_at_the_first_line() {
        let lines = ["one", "two", "three"];
        let mut menu = SearchMenu::searching(String::new(), &lines);
        menu.step(-1, &lines);
        assert_eq!(menu.at(&lines), Some(0));
        menu.step(7, &lines);
        assert_eq!(menu.at(&lines), Some(2));

        menu.search("t".to_owned(), &["two", "three"]);
        assert_eq!(menu.query(), "t");
        assert_eq!(menu.at(&["two", "three"]), Some(0));
    }

    #[test]
    fn a_line_that_is_gone_leaves_me_at_none_until_i_move_also_the_first_that_i_never_moved_from() {
        let mut menu = SearchMenu::searching(String::new(), &["one", "two"]);
        assert_eq!(menu.at(&["zero", "one"]), Some(1), "I stay on it");
        assert_eq!(menu.at(&["two", "three"]), None);
        menu.step(1, &["two", "three"]);
        assert_eq!(menu.at(&["two", "three"]), Some(0));
        menu.step(1, &[]);
        assert_eq!(menu.at(&["two"]), None);
    }
}
