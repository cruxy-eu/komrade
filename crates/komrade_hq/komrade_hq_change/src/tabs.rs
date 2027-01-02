//! Tabs in a line of code. Each goes to its next stop, as in an editor: the font of the window knows other ones, which do
//! not grow with the code.

use std::borrow::Cow;
use std::ops::Range;

/// A stop is so many letters behind the one before.
const STOP: usize = 4;

/// How many letters wide `line` is drawn.
pub fn columns_of(line: &str) -> usize {
    line.chars().fold(0, |column, it| match it {
        '\t' => next_stop(column),
        _ => column + 1,
    })
}

fn next_stop(column: usize) -> usize {
    (column / STOP + 1) * STOP
}

/// A line of code as it is drawn, with spaces in the place of each tab. Every place in it is a byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spaced<'a> {
    pub text: Cow<'a, str>,
    pub tabs: Tabs,
}

/// Where the tabs of a line are, the first one first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tabs(Vec<Tab>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tab {
    /// Where it is in the line.
    at: usize,
    /// Where it begins as it is drawn.
    drawn: usize,
    spaces: usize,
}

impl<'a> Spaced<'a> {
    pub fn of(line: &'a str) -> Self {
        if !line.contains('\t') {
            return Self {
                text: Cow::Borrowed(line),
                tabs: Tabs::default(),
            };
        }
        let (mut text, mut tabs, mut column) = (String::new(), Vec::new(), 0);
        for (at, it) in line.char_indices() {
            match it {
                '\t' => {
                    let spaces = next_stop(column) - column;
                    let drawn = text.len();
                    tabs.push(Tab { at, drawn, spaces });
                    text.extend(std::iter::repeat_n(' ', spaces));
                    column += spaces;
                }
                _ => {
                    text.push(it);
                    column += 1;
                }
            }
        }
        Self {
            text: Cow::Owned(text),
            tabs: Tabs(tabs),
        }
    }
}

impl Tabs {
    /// Where the bytes of `line` are drawn.
    pub fn drawn(&self, line: Range<usize>) -> Range<usize> {
        let drawn = |at: usize| {
            let before = self.0.iter().take_while(|it| it.at < at);
            at + before.map(|it| it.spaces - 1).sum::<usize>()
        };
        drawn(line.start)..drawn(line.end)
    }

    /// The character of the line that is drawn at `drawn`. All of a tab is that tab.
    pub fn character_at(&self, drawn: usize) -> usize {
        match self.last_before(drawn) {
            Some(tab) if drawn < tab.drawn + tab.spaces => tab.at,
            Some(tab) => tab.at + 1 + (drawn - tab.drawn - tab.spaces),
            None => drawn,
        }
    }

    /// The place between two characters of the line that is nearest to `drawn`.
    pub fn nearest_to(&self, drawn: usize) -> usize {
        match self.last_before(drawn) {
            Some(tab) if 2 * (drawn - tab.drawn) < tab.spaces => tab.at,
            Some(tab) if drawn < tab.drawn + tab.spaces => tab.at + 1,
            Some(_) | None => self.character_at(drawn),
        }
    }

    fn last_before(&self, drawn: usize) -> Option<&Tab> {
        self.0.iter().take_while(|it| it.drawn <= drawn).last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_goes_to_its_next_stop_and_a_line_is_as_wide_as_it_is_drawn() {
        for (line, drawn) in [
            ("", ""),
            ("let a", "let a"),
            ("\tlet a", "    let a"),
            ("a\tb", "a   b"),
            ("abc\tb", "abc b"),
            ("abcd\tb", "abcd    b"),
            ("é\t\tb", "é       b"),
        ] {
            assert_eq!(Spaced::of(line).text, drawn);
            assert_eq!(columns_of(line), drawn.chars().count(), "{line:?}");
        }
    }

    #[test]
    fn a_part_of_a_line_is_found_where_it_is_drawn_and_back() {
        let line = "é\tab\tc";
        let Spaced { text, tabs } = Spaced::of(line);
        assert_eq!(text, "é   ab  c");
        for part in ["é", "ab", "c", "\tab\t"] {
            let at = line.find(part).unwrap();
            let drawn = tabs.drawn(at..at + part.len());
            assert_eq!(text[drawn.clone()], part.replace("\tab\t", "   ab  "));
            assert_eq!(tabs.character_at(drawn.start), at);
            assert_eq!(tabs.nearest_to(drawn.end), at + part.len());
        }
    }

    #[test]
    fn a_press_in_a_tab_is_on_it_and_a_drag_goes_to_the_nearer_end_of_it() {
        let tabs = Spaced::of("\tab").tabs;
        assert_eq!(
            [0, 1, 2, 3, 4].map(|at| tabs.character_at(at)),
            [0, 0, 0, 0, 1]
        );
        assert_eq!(
            [0, 1, 2, 3, 4].map(|at| tabs.nearest_to(at)),
            [0, 0, 1, 1, 1]
        );
    }
}
