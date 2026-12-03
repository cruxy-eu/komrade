//! The state of one window: the inbox it holds, where the selection is, and how its stream stands.

use std::collections::BTreeMap;

use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_review_api::{Inbox, InboxChange, Refresh, Timestamp};
use komrade_review_diff::Layout;

use crate::arrange::{self, Filter};
use crate::files::{ChangedFiles, DiffStyle, Files};
use crate::keymap::{self, Focus};
use crate::view::{self, View};

/// A message of the live stream of review.
pub type InboxMessage = StreamMessage<Inbox, InboxChange>;

/// What reaches the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// The window is on the screen.
    WindowOpened,
    /// The window came to the front.
    WindowActivated,
    /// Something I did, by a key or a click.
    Command(Command),
    /// The stream of review brought a message.
    Review(InboxMessage),
    /// The stream of review did not open. The shell tries again, and says so each time.
    StreamRefused(Refusal),
    /// The stream of review ended after it was open.
    StreamEnded,
    /// What the row `row` changes was said.
    Files { row: String, files: ChangedFiles },
    /// The code has room for `columns` columns of its font.
    CodeResized { columns: u32 },
}

/// Something I did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Select the row after the selected one.
    NextRow,
    /// Select the row before the selected one.
    PreviousRow,
    /// Select the row that `row` names.
    SelectRow { row: String },
    /// Put the keys in the search field.
    OpenSearch,
    /// List the rows that have every word of `query`.
    Search { query: String },
    /// Put the keys back in the list, and keep what the search lists.
    KeepSearch,
    /// End the search, and list every row again.
    CloseSearch,
    /// List the items that `filter` keeps.
    Show { filter: Filter },
    /// Go to the file after the one I am at, in the selected row.
    NextFile,
    /// Go to the file before the one I am at, in the selected row.
    PreviousFile,
    /// Go to the file at `path`, in the selected row.
    SelectFile { path: String },
    /// Lay the diff out in `style`.
    LayOut { style: DiffStyle },
}

/// What the shell does for the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Open the live stream of review, and try until it opens.
    /// Each try that fails comes back as [`Input::StreamRefused`], and each message as [`Input::Review`].
    Follow,
    /// Ask review to ask its forges now.
    Send(Refresh),
}

/// Why the live stream of review did not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing answers on the daemon's socket.
    Unreachable,
    /// A daemon answers, and it serves no review that this app reads: the two are of different versions.
    NotServed,
}

/// How the stream of review stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    /// The stream is open, and the inbox is as review has it.
    Live,
    /// The stream is being opened. What the window holds is what it held last.
    Connecting,
    /// No daemon answers.
    NoDaemon,
    /// The daemon does not serve review as this app reads it.
    NotServed,
}

/// Which state of review the window holds: a revision means something in one run of the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Held {
    run: RunId,
    revision: Revision,
}

/// The search of the inbox, while there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Search {
    pub(crate) query: String,
    /// Whether the keys are in its field.
    pub(crate) focused: bool,
}

/// The state of one window of komrade HQ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hq {
    inbox: Inbox,
    held: Option<Held>,
    connection: Connection,
    /// When review last said something.
    as_of: Option<Timestamp>,
    /// The name of the selected row.
    selected: Option<String>,
    filter: Filter,
    search: Option<Search>,
    /// What each row changes, by the name of the row, as far as it was said.
    files: BTreeMap<String, Files>,
    /// The path of the file I am at in the selected row. With none, I am at its first file.
    file: Option<String>,
    diff_style: DiffStyle,
    /// How many columns of its font the code has room for, once the shell said so.
    code_columns: Option<u32>,
}

impl Default for Hq {
    fn default() -> Self {
        Self::new()
    }
}

impl Hq {
    /// A window that holds nothing yet, and whose stream is not open.
    pub fn new() -> Self {
        Self {
            inbox: Inbox::default(),
            held: None,
            connection: Connection::Connecting,
            as_of: None,
            selected: None,
            filter: Filter::All,
            search: None,
            files: BTreeMap::new(),
            file: None,
            diff_style: DiffStyle::default(),
            code_columns: None,
        }
    }

    /// Takes in one input at the moment `now`, and returns what the shell has to do.
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Effect> {
        let selected = self.selected.clone();
        let effects = self.take_in(input, now);
        // A row opens on its first file.
        if self.selected != selected {
            self.file = None;
        }
        effects
    }

    fn take_in(&mut self, input: Input, now: Timestamp) -> Vec<Effect> {
        match input {
            Input::WindowOpened => vec![Effect::Follow],
            Input::WindowActivated => match self.connection {
                Connection::Live => vec![Effect::Send(Refresh::default())],
                // A stream that opens makes review ask by itself.
                Connection::Connecting | Connection::NoDaemon | Connection::NotServed => Vec::new(),
            },
            Input::Command(command) => {
                self.run(command);
                Vec::new()
            }
            Input::Review(message) => {
                self.connection = Connection::Live;
                self.as_of = Some(now);
                self.keeping_the_selection(|hq| hq.take(message));
                Vec::new()
            }
            Input::StreamRefused(refusal) => {
                self.connection = match refusal {
                    Refusal::Unreachable => Connection::NoDaemon,
                    Refusal::NotServed => Connection::NotServed,
                };
                Vec::new()
            }
            Input::StreamEnded => {
                self.connection = Connection::Connecting;
                vec![Effect::Follow]
            }
            Input::Files { row, files } => {
                self.files.insert(row, Files::read(files));
                Vec::new()
            }
            Input::CodeResized { columns } => {
                self.code_columns = Some(columns);
                Vec::new()
            }
        }
    }

    /// What the window shows now.
    pub fn view(&self) -> View {
        view::of(self)
    }

    /// The command that `key` runs now. A key is written as gpui writes a keystroke: `j`, `/`, `escape`.
    pub fn command_for(&self, key: &str) -> Option<Command> {
        keymap::command_for(key, self.focus())
    }

    /// Where the keys go now.
    pub fn focus(&self) -> Focus {
        match &self.search {
            Some(search) if search.focused => Focus::Search,
            _ => Focus::Inbox,
        }
    }

    pub(crate) fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    pub(crate) fn connection(&self) -> Connection {
        self.connection
    }

    pub(crate) fn as_of(&self) -> Option<Timestamp> {
        self.as_of
    }

    pub(crate) fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub(crate) fn filter(&self) -> Filter {
        self.filter
    }

    pub(crate) fn search(&self) -> Option<&Search> {
        self.search.as_ref()
    }

    /// What was said of what the row `row` changes.
    pub(crate) fn files_of(&self, row: &str) -> Option<&Files> {
        self.files.get(row)
    }

    /// The path of the file I am at among `files`: the one I went to, or the first one.
    pub(crate) fn file_in<'a>(&self, files: &'a Files) -> Option<&'a str> {
        let paths = files.paths();
        let went_to = paths
            .iter()
            .find(|path| Some(**path) == self.file.as_deref());
        went_to.or(paths.first()).copied()
    }

    /// How a diff is laid out now.
    pub(crate) fn layout(&self) -> Layout {
        self.diff_style.layout(self.code_columns)
    }

    /// The words of the search, or none without a search.
    pub(crate) fn words(&self) -> Vec<String> {
        self.search
            .as_ref()
            .map(|search| arrange::words(&search.query))
            .unwrap_or_default()
    }

    fn listed_rows(&self) -> Vec<String> {
        arrange::listed_rows(&self.inbox, self.filter, &self.words())
    }

    /// Takes in a message of review. A change that is not later than what the window holds is left out,
    /// and so is one that comes before any snapshot.
    fn take(&mut self, message: InboxMessage) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.inbox = snapshot.state;
                self.held = Some(Held {
                    run: snapshot.run,
                    revision: snapshot.revision,
                });
            }
            StreamMessage::Change(change) => {
                let Some(held) = &mut self.held else {
                    return;
                };
                if change.revision > held.revision {
                    self.inbox.apply(change.change);
                    held.revision = change.revision;
                }
            }
        }
    }

    fn run(&mut self, command: Command) {
        match command {
            Command::NextRow => self.step(1),
            Command::PreviousRow => self.step(-1),
            Command::SelectRow { row } => {
                if self.listed_rows().contains(&row) {
                    self.selected = Some(row);
                }
            }
            Command::OpenSearch => match &mut self.search {
                Some(search) => search.focused = true,
                None => {
                    self.search = Some(Search {
                        query: String::new(),
                        focused: true,
                    });
                }
            },
            Command::Search { query } => {
                let focused = self.search.as_ref().is_none_or(|search| search.focused);
                self.keeping_the_selection(|hq| hq.search = Some(Search { query, focused }));
            }
            Command::KeepSearch => match &mut self.search {
                Some(search) if arrange::words(&search.query).is_empty() => self.search = None,
                Some(search) => search.focused = false,
                None => {}
            },
            Command::CloseSearch => self.keeping_the_selection(|hq| hq.search = None),
            Command::Show { filter } => self.keeping_the_selection(|hq| hq.filter = filter),
            Command::NextFile => self.step_file(1),
            Command::PreviousFile => self.step_file(-1),
            Command::SelectFile { path } => {
                let listed = self
                    .selected_files()
                    .is_some_and(|files| files.paths().contains(&path.as_str()));
                if listed {
                    self.file = Some(path);
                }
            }
            Command::LayOut { style } => self.diff_style = style,
        }
    }

    fn selected_files(&self) -> Option<&Files> {
        self.files.get(self.selected.as_ref()?)
    }

    /// Moves to the file `by` files further in the selected row, and stops at its first and its last file.
    fn step_file(&mut self, by: isize) {
        let Some(files) = self.selected.as_ref().and_then(|row| self.files.get(row)) else {
            return;
        };
        let paths = files.paths();
        let Some(last) = paths.len().checked_sub(1) else {
            return;
        };
        let at = self
            .file
            .as_deref()
            .and_then(|file| paths.iter().position(|path| *path == file))
            .unwrap_or(0);
        self.file = Some(paths[at.saturating_add_signed(by).min(last)].to_owned());
    }

    /// Moves the selection by `by` rows of the list, and stops at its ends. With nothing selected, it selects the
    /// first row.
    fn step(&mut self, by: isize) {
        let rows = self.listed_rows();
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let at = self
            .selected
            .as_ref()
            .and_then(|selected| rows.iter().position(|row| row == selected));
        let next = match at {
            Some(at) => at.saturating_add_signed(by).min(last),
            None => 0,
        };
        self.selected = Some(rows[next].clone());
    }

    /// Changes what is listed, and keeps the selection on its row.
    /// When that row is not listed any more, the selection goes to the row that took its place, and to the last row
    /// when it was the last. With nothing selected, the first row is.
    fn keeping_the_selection(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.listed_rows();
        let was_at = self
            .selected
            .as_ref()
            .and_then(|selected| before.iter().position(|row| row == selected));
        change(self);
        let rows = self.listed_rows();
        let still_listed = self
            .selected
            .as_ref()
            .is_some_and(|selected| rows.contains(selected));
        if still_listed {
            return;
        }
        let Some(last) = rows.len().checked_sub(1) else {
            self.selected = None;
            return;
        };
        self.selected = Some(rows[was_at.unwrap_or(0).min(last)].clone());
    }
}
