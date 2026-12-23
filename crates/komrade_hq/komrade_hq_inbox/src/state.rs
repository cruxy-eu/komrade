//! The state of the inbox: what review said, where the selection is, and what is listed.

use std::collections::BTreeSet;

use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_hq_shell::{ChangeRef, Focus, Hint, RowId, SelectedBy, Timestamp, UnreadCounts};
use komrade_kernel::SessionId;
use komrade_review_api::{Inbox, InboxChange};

use crate::arrange::{self, ChangedIn, DisplayOptions, Filter, FolderId, Listing, Show};
use crate::keymap::{self, Searching, Session};
use crate::view::{self, InboxView};

/// A message of the live stream of review.
pub type InboxMessage = StreamMessage<Inbox, InboxChange>;

/// What reaches the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxInput {
    /// The stream of review brought a message.
    Review(InboxMessage),
    /// Something I did, by a key or a click.
    Command(InboxCommand),
}

/// Something I did in the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxCommand {
    /// Select the row after the selected one.
    NextRow,
    /// Select the row before the selected one.
    PreviousRow,
    /// Select the row that `row` names.
    SelectRow { row: RowId },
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
    /// Open the menu of Display options, or close it.
    ToggleDisplayOptions,
    /// Work out the read state of each item against this head.
    CountUnread { counts: UnreadCounts },
    /// List the items that `show` keeps, whatever the filter.
    ShowItems { show: Show },
    /// List the items that changed in this window of time.
    ChangeIn { changed_in: ChangedIn },
    /// Do what the selected line does: the last line of the list widens the window of time one step.
    /// A row does nothing yet.
    OpenSelected,
    /// Collapse a folder, or expand it: whether the items in it are drawn.
    ToggleFolder { folder: FolderId },
    /// Open the session of the selected row in my terminal. A row without a session has none to open.
    OpenSession,
}

/// What names the last line of the list, which says what the time filter leaves out. It is selected as a row is,
/// and no row has its name: a source names its rows with a kind before a colon.
pub const LEFT_OUT: &str = "left-out";

/// What happened in the inbox that the rest of the app may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxEvent {
    /// The selection came to another row, or to none, the selected row names another change than it did, or I
    /// selected the row that the selection had come to by itself.
    Selected(Option<SelectedRow>),
    /// The keys went into the search field.
    SearchEntered,
    /// The keys left the search field.
    SearchLeft,
    /// A line of Display options is another value: the app keeps them, and follows review with the head that
    /// counts.
    DisplayOptionsChanged(DisplayOptions),
    /// Review said how current its sources are now: one of them answered, or another one is listed.
    SourcesChanged,
    /// I chose to open this session, the session of the selected row, in my terminal.
    SessionChosen(SessionId),
}

/// The selected row, as the rest of the app knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedRow {
    pub row: RowId,
    /// The change it names, when a branch is attached to it: the repository and the branch, as review states them.
    /// What review knows of that change, its pull request among it, is what the stream of the change says.
    pub change: Option<ChangeRef>,
    pub by: SelectedBy,
}

/// Which state of review the inbox holds: a revision means something in one run of the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Held {
    run: RunId,
    revision: Revision,
}

/// Whether the menu of Display options is open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Menu {
    #[default]
    Closed,
    Open,
}

/// The state of the inbox of one window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxState {
    inbox: Inbox,
    held: Option<Held>,
    /// The name of the selected row.
    selected: Option<String>,
    selected_by: SelectedBy,
    filter: Filter,
    display: DisplayOptions,
    /// Whether the menu of Display options is open.
    menu: Menu,
    /// The folders that I collapsed, for as long as the window is open.
    collapsed: BTreeSet<FolderId>,
    /// The words of the search as I wrote them, while there is one.
    search: Option<String>,
    /// The moment of the last input, which the age of an item is judged at.
    now: Timestamp,
    /// What the window shows, as of the last input.
    view: InboxView,
    /// The selected row as the last event said it.
    said: Option<SelectedRow>,
}

impl Default for InboxState {
    fn default() -> Self {
        Self::new()
    }
}

impl InboxState {
    /// An inbox that holds nothing yet, with Display options as they start.
    pub fn new() -> Self {
        Self::with_display(DisplayOptions::default())
    }

    /// An inbox that holds nothing yet, with Display options as the app kept them.
    pub fn with_display(display: DisplayOptions) -> Self {
        let mut inbox = Self {
            inbox: Inbox::default(),
            held: None,
            selected: None,
            selected_by: SelectedBy::Itself,
            filter: Filter::default(),
            display,
            menu: Menu::default(),
            collapsed: BTreeSet::new(),
            now: Timestamp::default(),
            search: None,
            view: InboxView::default(),
            said: None,
        };
        (inbox.view, _) = view::of(&inbox);
        inbox
    }

    /// Takes in one input at the moment `now`, and returns what happened that the rest of the app may care about.
    /// The age of each item is judged at `now`: an item drops out of the window of time with the input after.
    pub fn handle(&mut self, input: InboxInput, now: Timestamp) -> Vec<InboxEvent> {
        let mut events = Vec::new();
        self.keeping_the_selection(|inbox| inbox.now = now);
        match input {
            InboxInput::Review(message) => {
                let sources = self.inbox.sources.clone();
                self.keeping_the_selection(|inbox| {
                    inbox.take(message);
                    inbox.expand_around_the_selection();
                });
                if self.inbox.sources != sources {
                    events.push(InboxEvent::SourcesChanged);
                }
            }
            InboxInput::Command(command) => self.run(command, &mut events),
        }
        let (view, mut selected) = view::of(self);
        self.view = view;
        if let (Some(now), Some(before)) = (&mut selected, &self.said)
            && now.row == before.row
            && now.change != before.change
        {
            self.selected_by = SelectedBy::Itself;
            now.by = SelectedBy::Itself;
        }
        if selected != self.said {
            self.said.clone_from(&selected);
            events.push(InboxEvent::Selected(selected));
        }
        events
    }

    /// What the window shows of the inbox now.
    pub fn view(&self) -> &InboxView {
        &self.view
    }

    /// The keys of the inbox that work while the keys are at `focus`.
    pub fn hints(&self, focus: Focus) -> Vec<Hint> {
        let searching = match self.search {
            Some(_) => Searching::Held,
            None => Searching::NotHeld,
        };
        let session = match self
            .view
            .strip
            .as_ref()
            .and_then(|strip| strip.session.as_ref())
        {
            Some(_) => Session::Selected,
            None => Session::None,
        };
        keymap::hints(focus, searching, session)
    }

    pub(crate) fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    pub(crate) fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub(crate) fn selected_by(&self) -> SelectedBy {
        self.selected_by
    }

    pub(crate) fn filter(&self) -> Filter {
        self.filter
    }

    /// Display options, as they are now.
    pub fn display(&self) -> DisplayOptions {
        self.display
    }

    pub(crate) fn menu(&self) -> Menu {
        self.menu
    }

    pub(crate) fn search(&self) -> Option<&str> {
        self.search.as_deref()
    }

    /// The words of the search, or none without a search.
    pub(crate) fn words(&self) -> Vec<String> {
        self.search
            .as_deref()
            .map(arrange::words)
            .unwrap_or_default()
    }

    /// The names of the listed rows, in the order of the list, and the last line when it is there.
    fn listed_rows(&self) -> Vec<String> {
        let words = self.words();
        let mut rows = arrange::listed_rows(&self.inbox, self.listing(&words));
        if arrange::left_out(&self.inbox, self.listing(&words)).0 > 0 {
            rows.push(LEFT_OUT.to_owned());
        }
        rows
    }

    /// What decides which items are listed now, with `words` as the words of the search.
    pub(crate) fn listing<'a>(&'a self, words: &'a [String]) -> Listing<'a> {
        Listing {
            filter: self.filter,
            show: self.display.show,
            changed_in: self.display.changed_in,
            words,
            selected: self.selected.as_deref(),
            collapsed: &self.collapsed,
            now: self.now,
        }
    }

    /// Takes in a message of review. A change that is not later than what the inbox holds is left out,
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

    fn run(&mut self, command: InboxCommand, events: &mut Vec<InboxEvent>) {
        match command {
            InboxCommand::NextRow => self.step(1),
            InboxCommand::PreviousRow => self.step(-1),
            InboxCommand::SelectRow { row } => {
                let listed = self.listed_rows();
                if listed.iter().any(|listed| listed == row.as_str()) {
                    self.select(row.as_str().to_owned());
                }
            }
            InboxCommand::OpenSearch => {
                self.search.get_or_insert_default();
                events.push(InboxEvent::SearchEntered);
            }
            InboxCommand::Search { query } => {
                // A search that starts with its words was typed into the field, so the keys are there.
                if self.search.is_none() {
                    events.push(InboxEvent::SearchEntered);
                }
                self.search_for(Some(query));
            }
            InboxCommand::KeepSearch => {
                if let Some(query) = &self.search {
                    if arrange::words(query).is_empty() {
                        self.search = None;
                    }
                    events.push(InboxEvent::SearchLeft);
                }
            }
            InboxCommand::CloseSearch => {
                self.search_for(None);
                events.push(InboxEvent::SearchLeft);
            }
            InboxCommand::Show { filter } => {
                self.keeping_the_selection(|inbox| inbox.filter = filter);
            }
            InboxCommand::ToggleDisplayOptions => {
                self.menu = match self.menu {
                    Menu::Closed => Menu::Open,
                    Menu::Open => Menu::Closed,
                };
            }
            InboxCommand::ToggleFolder { folder } => self.keeping_the_selection(|inbox| {
                if !inbox.collapsed.remove(&folder) {
                    inbox.collapsed.insert(folder);
                }
            }),
            InboxCommand::CountUnread { counts } => {
                if counts != self.display.unread_counts {
                    self.display.unread_counts = counts;
                    events.push(InboxEvent::DisplayOptionsChanged(self.display));
                }
            }
            InboxCommand::ChangeIn { changed_in } => self.change_in(changed_in, events),
            InboxCommand::OpenSelected => {
                let on_the_last_line = self.selected.as_deref() == Some(LEFT_OUT);
                if let Some(wider) = self.display.changed_in.wider()
                    && on_the_last_line
                {
                    self.change_in(wider, events);
                }
            }
            InboxCommand::OpenSession => {
                let session = self
                    .view
                    .strip
                    .as_ref()
                    .and_then(|strip| strip.session.as_ref());
                if let Some(session) = session {
                    events.push(InboxEvent::SessionChosen(session.id.clone()));
                }
            }
            InboxCommand::ShowItems { show } => {
                if show != self.display.show {
                    self.keeping_the_selection(|inbox| inbox.display.show = show);
                    events.push(InboxEvent::DisplayOptionsChanged(self.display));
                }
            }
        }
    }

    /// Lists the items that changed in `changed_in`, and says so when that is another window.
    fn change_in(&mut self, changed_in: ChangedIn, events: &mut Vec<InboxEvent>) {
        if changed_in != self.display.changed_in {
            self.keeping_the_selection(|inbox| inbox.display.changed_in = changed_in);
            events.push(InboxEvent::DisplayOptionsChanged(self.display));
        }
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
        self.select(rows[next].clone());
    }

    /// Selects the listed row that I chose.
    fn select(&mut self, row: String) {
        self.selected = Some(row);
        self.selected_by = SelectedBy::Me;
    }

    /// Searches for `query`, or ends the search. A search looks into the folders I collapsed, so when it ends the
    /// ones around the row it is on are expanded.
    fn search_for(&mut self, query: Option<String>) {
        self.keeping_the_selection(|inbox| {
            inbox.search = query;
            inbox.expand_around_the_selection();
        });
    }

    /// Expands the folders around the selected row, so that it is drawn. While a search has a word every folder is.
    fn expand_around_the_selection(&mut self) {
        if !self.words().is_empty() {
            return;
        }
        let around = self
            .selected
            .as_deref()
            .map(|row| arrange::folders_around(&self.inbox, row))
            .unwrap_or_default();
        for folder in around {
            self.collapsed.remove(&folder);
        }
    }

    /// Changes what is listed, and keeps the selection on its row.
    /// When that row is not drawn any more, the selection goes to the row that took its place, and to the last row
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
        self.selected_by = SelectedBy::Itself;
        let Some(last) = rows.len().checked_sub(1) else {
            self.selected = None;
            return;
        };
        self.selected = Some(rows[was_at.unwrap_or(0).min(last)].clone());
    }
}
