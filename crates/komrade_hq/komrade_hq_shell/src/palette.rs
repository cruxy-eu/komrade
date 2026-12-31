//! The command palette: one search field over everything that the app can do and go to.
//!
//! It names no feature. Each feature offers what it has as an [`Offer`] with a command of its own, the app joins the
//! offers, and the palette searches them, holds which one I am at, and hands back the command of the one I choose.

use std::borrow::Cow;

use crate::commands::Kind;
use crate::keymap::{Binding, Focus};

/// What the palette is open on: everything, or one thing alone, as Display options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// What names it. A feature that has a page of its own knows it by this.
    pub name: Cow<'static, str>,
    /// What stands in the search field while nothing is typed.
    pub asks: Cow<'static, str>,
}

impl Page {
    /// Every command that can be done now, and every place of every feature.
    pub const EVERYTHING: Self = Self {
        name: Cow::Borrowed("everything"),
        asks: Cow::Borrowed("Search workspaces, sessions, pull requests and commands"),
    };

    /// A line for each of Display options, whichever feature it is of.
    pub const DISPLAY_OPTIONS: Self = Self {
        name: Cow::Borrowed("display-options"),
        asks: Cow::Borrowed("Display options"),
    };

    /// What the open workspace can have another tab of, which drops from the "+" after its tabs.
    pub const NEW_TAB: Self = Self {
        name: Cow::Borrowed("new-tab"),
        asks: Cow::Borrowed("Search"),
    };

    /// The files of the open workspace, by their names.
    pub const FILES: Self = Self {
        name: Cow::Borrowed("files"),
        asks: Cow::Borrowed("Go to a file"),
    };
}

/// What a line of the palette is, as its icon says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    Workspace,
    Session,
    /// A session that Claude runs in.
    Claude,
    PullRequest,
    Draft,
    File,
    /// A file that was deleted. Its name is struck through.
    GoneFile,
    /// A file that I viewed, which has its tick.
    ViewedFile,
    /// Both.
    ViewedGoneFile,
    /// Messages.
    WalkieTalkie,
    /// What waits for my answer.
    Hotline,
    /// What happened.
    Journal,
    Search,
    /// List fewer things.
    Filter,
    /// Ask the sources again.
    Refresh,
    /// A setting, or all of them.
    Options,
    /// The list at the side of the window.
    Sidebar,
    /// The files at the other side.
    Files,
    /// A pane next to another one.
    Pane,
    /// The code in two columns.
    Columns,
    /// Make a new one.
    New,
    /// End what runs.
    Stop,
}

/// What stands at the end of a line, after its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// How the checks of a pull request stand.
    Passed,
    Running,
    Failed,
    /// It has something new.
    Unread,
}

/// What the palette does once a line is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    Closes,
    /// It stays open, at the same line, as for a setting whose next value I may want too.
    Stays,
}

/// One line of the palette: something that a feature offers, and the command `C` that choosing it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer<C> {
    /// What names it. No other line has the name, and it keeps it while what it says changes.
    pub id: String,
    /// The caption that it stands under. The lines under one caption are together.
    pub under: &'static str,
    /// What kind of command it is, or none for a thing to go to or to set.
    pub kind: Option<Kind>,
    pub symbol: Option<Symbol>,
    pub title: String,
    /// What stands behind the title, fainter.
    pub beside: String,
    /// What stands at the right: the key of a command, or how a thing stands.
    pub right: String,
    pub mark: Option<Mark>,
    /// What a search reads too, and the line does not show.
    pub words: String,
    pub command: C,
    pub then: Then,
}

impl<C> Offer<C> {
    /// The same line, with the command of the app that `command` makes of its own.
    pub fn map<D>(self, command: impl FnOnce(C) -> D) -> Offer<D> {
        Offer {
            id: self.id,
            under: self.under,
            kind: self.kind,
            symbol: self.symbol,
            title: self.title,
            beside: self.beside,
            right: self.right,
            mark: self.mark,
            words: self.words,
            command: command(self.command),
            then: self.then,
        }
    }

    /// Whether every one of `words` is in what a search reads of it, in any order.
    fn has(&self, words: &[String]) -> bool {
        let read = [
            self.under,
            &self.title,
            &self.beside,
            &self.right,
            &self.words,
        ]
        .map(str::to_lowercase);
        words
            .iter()
            .all(|word| read.iter().any(|text| text.contains(word.as_str())))
    }
}

/// Something I did in the palette while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteCommand {
    /// List the lines that have every word of `query`.
    Search {
        query: String,
    },
    Next,
    Previous,
    /// Choose the line I am at.
    Choose,
    /// Choose the line that `id` names.
    ChooseLine {
        id: String,
    },
    Close,
}

impl PaletteCommand {
    /// Whether I type with it, in a field.
    pub fn is_typing(&self) -> bool {
        match self {
            Self::Search { .. } => true,
            Self::Next | Self::Previous | Self::Choose | Self::ChooseLine { .. } | Self::Close => {
                false
            }
        }
    }

    /// Whether it goes on while I hold its key.
    pub fn repeats(&self) -> bool {
        matches!(self, Self::Next | Self::Previous)
    }
}

/// Every key of the palette.
pub const PALETTE_KEYS: [Binding<PaletteCommand>; 5] = [
    Binding {
        key: "down",
        focus: Focus::Menu,
        command: PaletteCommand::Next,
    },
    Binding {
        key: "up",
        focus: Focus::Menu,
        command: PaletteCommand::Previous,
    },
    Binding {
        key: "enter",
        focus: Focus::Menu,
        command: PaletteCommand::Choose,
    },
    Binding {
        key: "escape",
        focus: Focus::Menu,
        command: PaletteCommand::Close,
    },
    Binding {
        key: "cmd-k",
        focus: Focus::Menu,
        command: PaletteCommand::Close,
    },
];

/// The line that I am at.
#[derive(Debug, Clone, PartialEq, Eq)]
enum At {
    /// The first one there is, once the lines are known: the palette just opened, or I typed.
    TheFirst,
    /// The line of this name. When it is gone I am at none, until I move or type: I chose no other.
    Line(String),
}

/// The state of a palette that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    page: Page,
    query: String,
    at: At,
}

/// What the window shows of the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteView<C> {
    pub page: Page,
    /// What I typed.
    pub query: String,
    /// The lines that the search leaves.
    pub lines: Vec<Offer<C>>,
    /// The place among them of the one I am at.
    pub at: Option<usize>,
    /// What there is to say under them, as that not everything could be looked through.
    pub note: Option<String>,
}

/// What something I did in the palette leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Done<C> {
    Stays,
    Closes,
    /// I chose a line, which runs this command.
    Chose {
        command: C,
        then: Then,
    },
}

impl Palette {
    /// A palette that opens on `page`, with `query` typed in it, at its first line.
    pub(crate) fn on(page: Page, query: String) -> Self {
        Self {
            page,
            query,
            at: At::TheFirst,
        }
    }

    pub fn page(&self) -> &Page {
        &self.page
    }

    /// What I typed.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// What it shows of `offers`, everything that its page has now. While nothing is typed, it leaves out the commands
    /// that only move me.
    pub(crate) fn over<C>(&mut self, mut offers: Vec<Offer<C>>) -> PaletteView<C> {
        let words: Vec<String> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        offers.retain(|offer| match words.is_empty() {
            true => offer.kind != Some(Kind::Moves),
            false => offer.has(&words),
        });
        if let (At::TheFirst, Some(first)) = (&self.at, offers.first()) {
            self.at = At::Line(first.id.clone());
        }
        let at = match &self.at {
            At::TheFirst => None,
            At::Line(mine) => offers.iter().position(|offer| offer.id == *mine),
        };
        PaletteView {
            page: self.page.clone(),
            query: self.query.clone(),
            lines: offers,
            at,
            note: None,
        }
    }

    /// Does `command`, while the window shows `shown`.
    pub(crate) fn run<C: Clone>(
        &mut self,
        command: PaletteCommand,
        shown: &PaletteView<C>,
    ) -> Done<C> {
        let chosen = match command {
            PaletteCommand::Search { query } => {
                self.query = query;
                self.at = At::TheFirst;
                return Done::Stays;
            }
            PaletteCommand::Next => {
                self.step(1, shown);
                return Done::Stays;
            }
            PaletteCommand::Previous => {
                self.step(-1, shown);
                return Done::Stays;
            }
            PaletteCommand::Close => return Done::Closes,
            PaletteCommand::Choose => shown.at.and_then(|at| shown.lines.get(at)),
            PaletteCommand::ChooseLine { id } => {
                let chosen = shown.lines.iter().find(|line| line.id == id);
                if chosen.is_some() {
                    self.at = At::Line(id);
                }
                chosen
            }
        };
        chosen.map_or(Done::Stays, |chosen| Done::Chose {
            command: chosen.command.clone(),
            then: chosen.then,
        })
    }

    /// Goes `by` lines on, and stops at the ends, but for the short menu of the "+", which goes around them. From no
    /// line, it goes to the first.
    fn step<C>(&mut self, by: isize, shown: &PaletteView<C>) {
        let Some(last) = shown.lines.len().checked_sub(1) else {
            return;
        };
        let goes_around = self.page == Page::NEW_TAB;
        let to = shown.at.map_or(0, |at| match at.checked_add_signed(by) {
            Some(to) if to <= last => to,
            Some(_) if goes_around => 0,
            None if goes_around => last,
            _ => at,
        });
        self.at = At::Line(shown.lines[to].id.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(title: &str) -> Offer<String> {
        Offer {
            id: title.to_owned(),
            under: "Places",
            kind: None,
            symbol: Some(Symbol::Workspace),
            title: title.to_owned(),
            beside: "platform/0.19".to_owned(),
            right: "2h".to_owned(),
            mark: None,
            words: "Fix/Retry".to_owned(),
            command: format!("go to {title}"),
            then: Then::Closes,
        }
    }

    fn offers(titles: &[&str]) -> Vec<Offer<String>> {
        titles.iter().map(|title| offer(title)).collect()
    }

    fn at(view: &PaletteView<String>) -> Option<&str> {
        Some(view.lines[view.at?].title.as_str())
    }

    fn palette() -> Palette {
        Palette::on(Page::EVERYTHING, String::new())
    }

    #[test]
    fn it_stops_at_its_ends_and_a_search_starts_at_the_first_line_again() {
        let mut palette = palette();
        let all = offers(&["one", "two", "three"]);
        let mut view = palette.over(all.clone());
        assert_eq!(at(&view), Some("one"));
        for (command, comes_to) in [
            (PaletteCommand::Previous, "one"),
            (PaletteCommand::Next, "two"),
            (PaletteCommand::Next, "three"),
            (PaletteCommand::Next, "three"),
        ] {
            assert_eq!(palette.run(command, &view), Done::Stays);
            view = palette.over(all.clone());
            assert_eq!(at(&view), Some(comes_to));
        }

        let query = "t".to_owned();
        palette.run(PaletteCommand::Search { query }, &view);
        // The words that it does not show have a `t` too, so every line has.
        assert_eq!(at(&palette.over(all)), Some("one"));
    }

    #[test]
    fn it_searches_by_words_in_any_order_over_everything_a_line_says() {
        let found = |query: &str| {
            let mut palette = Palette::on(Page::EVERYTHING, query.to_owned());
            palette.over(offers(&["one", "two"])).lines.len()
        };
        assert_eq!(found(""), 2);
        assert_eq!(found("0.19 ONE"), 1);
        assert_eq!(found("one two"), 0);
        assert_eq!(found("places fix/retry 2h"), 2);
    }

    #[test]
    fn a_command_that_only_moves_me_is_listed_once_i_type() {
        let next = Offer {
            kind: Some(Kind::Moves),
            ..offer("next")
        };
        let all = vec![next, offer("one")];
        for (query, titles) in [
            ("", vec!["one"]),
            ("  ", vec!["one"]),
            ("next", vec!["next"]),
        ] {
            let view = Palette::on(Page::EVERYTHING, query.to_owned()).over(all.clone());
            let lines: Vec<&str> = view.lines.iter().map(|it| it.title.as_str()).collect();
            assert_eq!(lines, titles, "{query:?}");
            assert_eq!(view.at, Some(0));
        }
    }

    #[test]
    fn a_line_that_is_gone_leaves_me_at_none_and_enter_chooses_nothing_until_i_move() {
        let mut palette = palette();
        palette.over(offers(&["one", "two"]));
        assert_eq!(at(&palette.over(offers(&["zero", "one"]))), Some("one"));

        let without_it = palette.over(offers(&["two", "three"]));
        assert_eq!(without_it.at, None);
        assert_eq!(
            palette.run(PaletteCommand::Choose, &without_it),
            Done::Stays
        );
        palette.run(PaletteCommand::Next, &without_it);
        assert_eq!(at(&palette.over(offers(&["two", "three"]))), Some("two"));
    }

    #[test]
    fn choosing_a_line_hands_its_command_back() {
        let mut palette = palette();
        let view = palette.over(offers(&["one", "two"]));
        let chose = |title: &str| Done::Chose {
            command: format!("go to {title}"),
            then: Then::Closes,
        };
        assert_eq!(palette.run(PaletteCommand::Choose, &view), chose("one"));
        let id = "two".to_owned();
        let click = PaletteCommand::ChooseLine { id };
        assert_eq!(palette.run(click, &view), chose("two"));
        assert_eq!(palette.run(PaletteCommand::Close, &view), Done::Closes);
    }
}
