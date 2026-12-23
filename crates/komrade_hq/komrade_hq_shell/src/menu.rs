//! A menu that I search by typing: what I typed, and the line I am at.
//!
//! Whoever opens one holds it, says which lines it has and what choosing one does. Each line has a name of its own, so
//! I stay on it when the lines around it change.

/// The state of a menu that is open.
///
/// ```
/// use komrade_hq_shell::SearchMenu;
///
/// let mut menu = SearchMenu::default();
/// assert_eq!(menu.at(&["one", "two"]), Some(0));
/// menu.step(1, &["one", "two"]);
/// assert_eq!(menu.at(&["zero", "one", "two"]), Some(2));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchMenu {
    query: String,
    at: Option<String>,
}

impl SearchMenu {
    /// A menu that opens with `query` typed in its field.
    pub fn searching(query: String) -> Self {
        Self { query, at: None }
    }

    /// What I typed.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Searches for `query`, and goes to the first line that it leaves.
    pub fn search(&mut self, query: String) {
        self.query = query;
        self.at = None;
    }

    /// The place among `lines`, the names of the lines that the search leaves, of the one I am at: the first when the
    /// one I went to is not there, and none when there is no line.
    pub fn at(&self, lines: &[&str]) -> Option<usize> {
        let mine = self.at.as_deref();
        let place = lines.iter().position(|line| Some(*line) == mine);
        place.or((!lines.is_empty()).then_some(0))
    }

    /// Goes `by` lines further among `lines`, and stops at the ends.
    pub fn step(&mut self, by: isize, lines: &[&str]) {
        if let Some(at) = self.at(lines) {
            let to = at.saturating_add_signed(by).min(lines.len() - 1);
            self.at = Some(lines[to].to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stops_at_its_ends_and_a_search_starts_at_the_first_line() {
        let mut menu = SearchMenu::default();
        let lines = ["one", "two", "three"];
        menu.step(-1, &lines);
        assert_eq!(menu.at(&lines), Some(0));
        menu.step(7, &lines);
        assert_eq!(menu.at(&lines), Some(2));

        menu.search("t".to_owned());
        assert_eq!(menu.query(), "t");
        assert_eq!(menu.at(&["two", "three"]), Some(0));
    }

    #[test]
    fn a_line_that_is_gone_leaves_me_at_the_first_and_no_line_leaves_me_nowhere() {
        let mut menu = SearchMenu::default();
        menu.step(1, &["one", "two"]);
        assert_eq!(menu.at(&["one", "three"]), Some(0));
        assert_eq!(menu.at(&[]), None);
        menu.step(1, &[]);
        assert_eq!(menu.at(&["one", "two"]), Some(1));
    }
}
