//! The menu of the session in front: open it in my terminal, move its tab, close it, and end the session, which asks
//! first.

use komrade_kernel::SessionId;

use crate::panes::Way;
use crate::tabs::{SessionName, StartedBy};

/// Where the menu is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAt {
    /// Under the button that opens it.
    Button,
    /// Where I pressed the mouse, in points of the window.
    Pointer { x: i32, y: i32 },
}

/// A line of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuLine {
    OpenInMyTerminal,
    /// Move the tab to the pane that way, or into a new one.
    MoveTheTab(Way),
    CloseTheTab,
    /// Ask whether the session ends, in the same menu.
    AskToEnd,
    /// The answer that ends nothing.
    KeepRunning,
    End,
}

/// I chose to end it already, so that is the answer I am at, and escape keeps it.
const ANSWERS: [MenuLine; 2] = [MenuLine::End, MenuLine::KeepRunning];

/// Something I did in the menu while it is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    Next,
    Previous,
    /// Choose the line I am at.
    Choose,
    ChooseLine(MenuLine),
    Close,
}

impl MenuCommand {
    /// Whether it goes on while I hold its key.
    pub fn repeats(self) -> bool {
        matches!(self, Self::Next | Self::Previous)
    }

    pub(crate) fn of_key(key: &str) -> Option<Self> {
        match key {
            "down" => Some(Self::Next),
            "up" => Some(Self::Previous),
            "enter" => Some(Self::Choose),
            "escape" => Some(Self::Close),
            _ => None,
        }
    }
}

/// The state of a menu that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionMenu {
    session: SessionName,
    lines: Vec<MenuLine>,
    at: usize,
    opened: MenuAt,
}

/// The menu as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionMenuView {
    pub opened: MenuAt,
    /// What it asks, over its lines.
    pub asks: Option<String>,
    pub lines: Vec<MenuLineView>,
    /// The place among them of the one I am at.
    pub at: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuLineView {
    pub line: MenuLine,
    pub title: String,
    /// The key that does the same, as its caps read.
    pub caps: &'static str,
}

/// What something I did in the menu leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chosen {
    /// The menu stays open.
    Nothing,
    /// It closes, and this is done.
    Line(MenuLine),
    Closes,
}

impl SessionMenu {
    /// The menu of `session`, whose tab can go these `ways`.
    pub(crate) fn of(session: SessionName, opened: MenuAt, ways: Vec<Way>) -> Self {
        let moves = ways.into_iter().map(MenuLine::MoveTheTab);
        let lines = [MenuLine::OpenInMyTerminal].into_iter().chain(moves);
        // The tab of one that komrade started closes as it ends.
        let closes = match session.started_by {
            StartedBy::Komrade => None,
            StartedBy::NotKnown => Some(MenuLine::CloseTheTab),
        };
        let lines = lines.chain(closes).chain([MenuLine::AskToEnd]);
        Self {
            session,
            lines: lines.collect(),
            at: 0,
            opened,
        }
    }

    /// The menu that asks whether `session` ends.
    pub(crate) fn asking(session: SessionName, opened: MenuAt) -> Self {
        Self {
            session,
            lines: ANSWERS.to_vec(),
            at: 0,
            opened,
        }
    }

    pub fn session(&self) -> &SessionId {
        &self.session.id
    }

    pub(crate) fn run(&mut self, command: MenuCommand) -> Chosen {
        let last = self.lines.len() - 1;
        let line = match command {
            MenuCommand::Next => {
                self.at = if self.at == last { 0 } else { self.at + 1 };
                return Chosen::Nothing;
            }
            MenuCommand::Previous => {
                self.at = self.at.checked_sub(1).unwrap_or(last);
                return Chosen::Nothing;
            }
            MenuCommand::Close => return Chosen::Closes,
            MenuCommand::Choose => self.lines[self.at],
            MenuCommand::ChooseLine(line) => line,
        };
        // A press may have been for a line that is no longer there.
        if !self.lines.contains(&line) {
            return Chosen::Nothing;
        }
        match line {
            MenuLine::AskToEnd => {
                *self = Self::asking(self.session.clone(), self.opened);
                Chosen::Nothing
            }
            MenuLine::KeepRunning => Chosen::Closes,
            line => Chosen::Line(line),
        }
    }

    pub(crate) fn view(&self) -> SessionMenuView {
        let name = &self.session.name;
        let line = |line: &MenuLine| MenuLineView {
            line: *line,
            title: match line {
                MenuLine::OpenInMyTerminal => "Open in my terminal".to_owned(),
                MenuLine::MoveTheTab(Way::Left) => "Move the tab left".to_owned(),
                MenuLine::MoveTheTab(Way::Right) => "Move the tab right".to_owned(),
                MenuLine::MoveTheTab(Way::Up) => "Move the tab up".to_owned(),
                MenuLine::MoveTheTab(Way::Down) => "Move the tab down".to_owned(),
                MenuLine::CloseTheTab => "Close the tab".to_owned(),
                MenuLine::AskToEnd => "End the session…".to_owned(),
                MenuLine::KeepRunning => "Keep it running".to_owned(),
                MenuLine::End => format!("End {name}"),
            },
            caps: match line {
                MenuLine::MoveTheTab(Way::Left) => "⇧⌘←",
                MenuLine::MoveTheTab(Way::Right) => "⇧⌘→",
                MenuLine::MoveTheTab(Way::Up) => "⇧⌘↑",
                MenuLine::MoveTheTab(Way::Down) => "⇧⌘↓",
                MenuLine::CloseTheTab => "⌘W",
                _ => "",
            },
        };
        let asks = self.lines == ANSWERS;
        SessionMenuView {
            opened: self.opened,
            asks: asks.then(|| format!("End {name}? What runs in it stops.")),
            lines: self.lines.iter().map(line).collect(),
            at: self.at,
        }
    }
}
