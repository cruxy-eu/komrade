//! The state of the inbox: what review said, where the selection is, and what is listed.

use std::collections::BTreeSet;

use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_hq_shell::{
    ChangeRef, Focus, Hint, RowId, SearchMenu, SelectedBy, Timestamp, Toast, ToastSubject,
    UnreadCounts, command_for,
};
use komrade_kernel::SessionId;
use komrade_review_api::{Inbox, InboxChange};

use crate::adopting::{AdoptionOutcome, Adoptions, Answered};
use crate::apart::{Apart, Worktree};
use crate::arrange::{self, ChangedIn, DisplayOptions, Filter, FolderId, Listing, Show};
use crate::keymap::{self, Repositories, Searching, Session};
use crate::tiles;
use crate::view::{self, GroupView, InboxView};

/// A message of the live stream of review.
pub type InboxMessage = StreamMessage<Inbox, InboxChange>;

/// What reaches the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxInput {
    /// The stream of review brought a message.
    Review(InboxMessage),
    /// Something I did, by a key or a click.
    Command(InboxCommand),
    /// What came of adopting the worktree of `row`, which [`InboxEvent::WorktreeChosen`] said I chose.
    Adoption {
        row: RowId,
        outcome: AdoptionOutcome,
    },
}

/// Something I did in the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxCommand {
    /// Select the tile after the selected one.
    NextRow,
    /// Select the tile before the selected one.
    PreviousRow,
    /// Select the tile that `row` names, or the tile that has the repository that `row` names, at that repository.
    /// The tile that is selected already stays at the repository it is at.
    SelectRow { row: RowId },
    /// Show the next repository of the selected tile, and after its last one the first.
    NextRepository,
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
    /// A tile does nothing yet.
    OpenSelected,
    /// Collapse a folder, or expand it: whether the items in it are drawn.
    ToggleFolder { folder: FolderId },
    /// Open the menu of the worktrees of `group` that are not adopted. The search of the inbox goes on in it.
    OpenNotAdopted { group: String },
    /// Open the menu of the factory of the selected tile, or of the first factory that has one.
    OpenNotAdoptedHere,
    /// List the worktrees in the menu that have every word of `query`.
    SearchNotAdopted { query: String },
    /// Go to the next worktree in the menu.
    NextNotAdopted,
    /// Go to the previous worktree in the menu.
    PreviousNotAdopted,
    /// Choose the worktree in the menu that I am at.
    ChooseNotAdopted,
    /// Choose the worktree in the menu that `row` names.
    ChooseWorktree { row: RowId },
    /// Close the menu, and choose none.
    CloseNotAdopted,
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
    /// A menu opened, and has the keys.
    MenuEntered,
    /// The menu closed, and the keys go back to where they were.
    MenuLeft,
    /// I chose a worktree to adopt: the row that names it, and its directory on the daemon's machine. What comes of
    /// it is taken in as [`InboxInput::Adoption`].
    WorktreeChosen { row: RowId, directory: String },
    /// Say this in a toast.
    Say(Toast),
    /// What was said about this is over: take its toast away.
    Unsay(ToastSubject),
    /// The selection came to the worktree that I chose, which may be out of sight.
    ChosenSelected,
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

/// The menu of the worktrees of one factory that are not adopted, while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotAdopted {
    pub(crate) group: String,
    pub(crate) menu: SearchMenu,
}

/// The state of the inbox of one window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxState {
    inbox: Inbox,
    held: Option<Held>,
    /// The name of the selected row: the one that the selected tile opened, which is the tile itself or one of its
    /// repositories.
    selected: Option<String>,
    selected_by: SelectedBy,
    filter: Filter,
    display: DisplayOptions,
    /// Whether the menu of Display options is open.
    menu: Menu,
    not_adopted: Option<NotAdopted>,
    /// The inbox as it is listed, worked out again when the inbox changes and not for each input.
    apart: Apart,
    adoptions: Adoptions,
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
            not_adopted: None,
            apart: Apart::default(),
            adoptions: Adoptions::default(),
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
        if !matches!(input, InboxInput::Review(_)) {
            self.keeping_the_selection(|inbox| inbox.now = now);
        }
        match input {
            InboxInput::Review(message) => {
                let sources = self.inbox.sources.clone();
                self.keeping_the_selection(|inbox| {
                    inbox.now = now;
                    inbox.take(message);
                    inbox.expand_around_the_selection();
                });
                if self.inbox.sources != sources {
                    events.push(InboxEvent::SourcesChanged);
                }
            }
            InboxInput::Command(command) => self.run(command, &mut events),
            InboxInput::Adoption { row, outcome } => {
                match self.adoptions.answer(row.as_str(), outcome) {
                    Answered::Select(row) => self.select_the_chosen(row, &mut events),
                    Answered::Say(toast) => events.push(InboxEvent::Say(toast)),
                    Answered::Nothing => {}
                }
            }
        }
        let settled = self.adoptions.settle(&self.inbox);
        events.extend(settled.unsay.into_iter().map(InboxEvent::Unsay));
        if let Some(adopted) = settled.select {
            self.select_the_chosen(adopted, &mut events);
        }
        let (mut view, mut selected) = view::of(self);
        // The menu is at its line, so it goes with it.
        let groups = &view.groups;
        let closed = view
            .not_adopted
            .take_if(|menu| !has_a_line(groups, &menu.group));
        if closed.is_some() {
            self.not_adopted = None;
            events.push(InboxEvent::MenuLeft);
        }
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

    /// The command that `key` runs while the keys are at `focus`. Escape runs none in the window when there is no search
    /// to close, so that something else may want it.
    pub fn command_for(&self, key: &str, focus: Focus) -> Option<InboxCommand> {
        command_for(&keymap::KEYMAP, key, focus).filter(|command| {
            let closes_nothing = *command == InboxCommand::CloseSearch && self.search.is_none();
            !closes_nothing
        })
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
        let repositories = match self.view.strip.as_ref().map(|strip| strip.switch.len()) {
            Some(1..) => Repositories::Several,
            Some(0) | None => Repositories::One,
        };
        keymap::hints(focus, searching, session, repositories)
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

    pub(crate) fn not_adopted(&self) -> Option<&NotAdopted> {
        self.not_adopted.as_ref()
    }

    pub(crate) fn adoptions(&self) -> &Adoptions {
        &self.adoptions
    }

    /// The inbox, and apart from it the worktrees that are behind the line of their factory.
    pub(crate) fn apart(&self) -> &Apart {
        &self.apart
    }

    fn put_the_selection_at(&mut self, row: Option<String>) {
        self.selected = row;
        if self.apart.changes_with(self.selected.as_deref()) {
            self.take_apart();
        }
    }

    fn take_apart(&mut self) {
        self.apart = Apart::of(&self.inbox, self.selected.as_deref());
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

    /// What can be selected, in the order of the list: the tiles that are drawn, and the last line when it is there.
    fn selectable(&self) -> Vec<Selectable> {
        let words = self.words();
        let listing = self.listing(&words);
        let arranged = arrange::arranged(&self.apart.inbox, listing);
        let tiles = tiles::drawn(&arranged.listed, listing);
        let mut selectable: Vec<Selectable> = tiles
            .iter()
            .map(|tile| Selectable {
                id: tile.row.id.clone(),
                opens: tile.opens().iter().map(|row| row.id.clone()).collect(),
                opens_first: tile.opens_first().id.clone(),
            })
            .collect();
        if arranged.left_out.0 > 0 {
            selectable.push(Selectable {
                id: LEFT_OUT.to_owned(),
                opens: vec![LEFT_OUT.to_owned()],
                opens_first: LEFT_OUT.to_owned(),
            });
        }
        selectable
    }

    /// The one of `selectable` that is selected, and where it is among them.
    fn selected_among<'a>(&self, selectable: &'a [Selectable]) -> Option<(usize, &'a Selectable)> {
        let selected = self.selected.as_deref()?;
        selectable
            .iter()
            .enumerate()
            .find(|(_, it)| it.id == selected || it.opens.iter().any(|row| row == selected))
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
        self.take_apart();
    }

    fn run(&mut self, command: InboxCommand, events: &mut Vec<InboxEvent>) {
        match command {
            InboxCommand::NextRow => self.step(1),
            InboxCommand::PreviousRow => self.step(-1),
            InboxCommand::SelectRow { row } => {
                let selectable = self.selectable();
                let is_at = |it: &Selectable| {
                    let selected = self.selected.as_ref()?;
                    it.opens.contains(selected).then(|| selected.clone())
                };
                let chosen = selectable.iter().find_map(|it| {
                    if it.opens.iter().any(|opens| opens == row.as_str()) {
                        Some(row.as_str().to_owned())
                    } else if it.id == row.as_str() {
                        Some(is_at(it).unwrap_or_else(|| it.opens_first.clone()))
                    } else {
                        None
                    }
                });
                if let Some(chosen) = chosen {
                    self.select(chosen);
                }
            }
            InboxCommand::NextRepository => {
                let selectable = self.selectable();
                let next = self.selected_among(&selectable).and_then(|(_, tile)| {
                    let at = tile
                        .opens
                        .iter()
                        .position(|it| Some(it) == self.selected.as_ref())?;
                    (tile.opens.len() > 1).then(|| tile.opens[(at + 1) % tile.opens.len()].clone())
                });
                if let Some(next) = next {
                    self.select(next);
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
            InboxCommand::OpenNotAdopted { group } => self.open_not_adopted(group, events),
            InboxCommand::OpenNotAdoptedHere => {
                if let Some(group) = view::group_of_the_menu(&self.view.groups) {
                    self.open_not_adopted(group.id.clone(), events);
                }
            }
            InboxCommand::SearchNotAdopted { query } => {
                if let Some(open) = &mut self.not_adopted {
                    let left = self.apart.behind(&open.group, &arrange::words(&query));
                    open.menu.search(query, &names(&left));
                }
            }
            InboxCommand::NextNotAdopted => self.step_in_the_menu(1),
            InboxCommand::PreviousNotAdopted => self.step_in_the_menu(-1),
            InboxCommand::ChooseNotAdopted => {
                let mut worktrees = self.in_the_menu();
                let at = self
                    .not_adopted
                    .as_ref()
                    .and_then(|open| open.menu.at(&names(&worktrees)));
                if let Some(at) = at {
                    self.choose(worktrees.swap_remove(at), events);
                }
            }
            InboxCommand::ChooseWorktree { row } => {
                let mut worktrees = self.in_the_menu().into_iter();
                if let Some(chosen) = worktrees.find(|worktree| worktree.line.row == row) {
                    self.choose(chosen, events);
                }
            }
            InboxCommand::CloseNotAdopted => {
                if self.not_adopted.take().is_some() {
                    events.push(InboxEvent::MenuLeft);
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

    fn open_not_adopted(&mut self, group: String, events: &mut Vec<InboxEvent>) {
        if self.not_adopted.is_some() || !has_a_line(&self.view.groups, &group) {
            return;
        }
        let query = match self.words().is_empty() {
            true => String::new(),
            false => self.search.clone().unwrap_or_default(),
        };
        self.menu = Menu::Closed;
        let left = self.apart.behind(&group, &arrange::words(&query));
        let menu = SearchMenu::searching(query, &names(&left));
        self.not_adopted = Some(NotAdopted { group, menu });
        events.push(InboxEvent::MenuEntered);
    }

    /// The worktrees that the menu lists, or none while it is closed.
    fn in_the_menu(&self) -> Vec<Worktree> {
        self.not_adopted
            .as_ref()
            .map(|open| {
                let words = arrange::words(open.menu.query());
                self.apart.behind(&open.group, &words)
            })
            .unwrap_or_default()
    }

    fn step_in_the_menu(&mut self, by: isize) {
        let worktrees = self.in_the_menu();
        if let Some(open) = &mut self.not_adopted {
            open.menu.step(by, &names(&worktrees));
        }
    }

    /// Closes the menu, and says which worktree I chose in it, unless that one is being adopted already.
    fn choose(&mut self, chosen: Worktree, events: &mut Vec<InboxEvent>) {
        self.not_adopted = None;
        events.push(InboxEvent::MenuLeft);
        let row = chosen.line.row;
        if self.adoptions.may_ask(row.as_str()) {
            let directory = chosen.directory;
            let over = self
                .adoptions
                .ask(row.as_str(), chosen.line.name, directory.clone());
            events.extend(over.map(InboxEvent::Unsay));
            events.push(InboxEvent::WorktreeChosen { row, directory });
        }
    }

    /// Selects the worktree that I chose, `row`, when the list has a tile for it. It reads nothing: choosing one to
    /// adopt is not looking at what changed in it.
    fn select_the_chosen(&mut self, row: String, events: &mut Vec<InboxEvent>) {
        let before = self.selected.clone();
        self.put_the_selection_at(Some(row.clone()));
        self.expand_around_the_selection();
        let selectable = self.selectable();
        let tile = selectable
            .iter()
            .find(|it| it.id == row || it.opens.contains(&row));
        let Some(tile) = tile else {
            self.put_the_selection_at(before);
            return;
        };
        if !tile.opens.contains(&row) {
            self.put_the_selection_at(Some(tile.opens_first.clone()));
        }
        self.selected_by = SelectedBy::Itself;
        events.push(InboxEvent::ChosenSelected);
    }

    /// Lists the items that changed in `changed_in`, and says so when that is another window.
    fn change_in(&mut self, changed_in: ChangedIn, events: &mut Vec<InboxEvent>) {
        if changed_in != self.display.changed_in {
            self.keeping_the_selection(|inbox| inbox.display.changed_in = changed_in);
            events.push(InboxEvent::DisplayOptionsChanged(self.display));
        }
    }

    /// Moves the selection by `by` tiles of the list, and stops at its ends. With nothing selected, it selects the
    /// first tile.
    fn step(&mut self, by: isize) {
        let selectable = self.selectable();
        let Some(last) = selectable.len().checked_sub(1) else {
            return;
        };
        let at = self.selected_among(&selectable).map(|(at, _)| at);
        let next = at.map_or(0, |at| at.saturating_add_signed(by).min(last));
        let stays = at == Some(next);
        match self.selected.clone().filter(|_| stays) {
            Some(selected) => self.select(selected),
            None => self.select(selectable[next].opens_first.clone()),
        }
    }

    /// Selects the listed row that I chose.
    fn select(&mut self, row: String) {
        self.adoptions.leave_the_selection();
        self.put_the_selection_at(Some(row));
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

    /// Changes what is listed, and keeps the selection on its tile, at its repository.
    /// When the tile has that repository no more, it is at the one it opens first. When the tile is not drawn any more,
    /// the selection goes to the tile that took its place, and to the last one when it was the last. With nothing
    /// selected, the first tile is.
    fn keeping_the_selection(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.selectable();
        let was = self
            .selected_among(&before)
            .map(|(at, tile)| (at, tile.id.clone()));
        change(self);
        let selectable = self.selectable();
        let is_open = |it: &Selectable| {
            self.selected
                .as_ref()
                .is_some_and(|row| it.opens.contains(row))
        };
        if selectable.iter().any(is_open) {
            return;
        }
        self.selected_by = SelectedBy::Itself;
        let Some(last) = selectable.len().checked_sub(1) else {
            self.put_the_selection_at(None);
            return;
        };
        let stays = was
            .as_ref()
            .and_then(|(_, id)| selectable.iter().find(|it| it.id == *id));
        let at = was.as_ref().map_or(0, |(at, _)| *at).min(last);
        self.put_the_selection_at(Some(stays.unwrap_or(&selectable[at]).opens_first.clone()));
    }
}

/// Whether the line of `group` is in the list.
fn has_a_line(groups: &[GroupView], group: &str) -> bool {
    groups
        .iter()
        .any(|it| it.id == group && it.not_adopted.is_some())
}

/// What names each of `worktrees` in the menu.
fn names(worktrees: &[Worktree]) -> Vec<&str> {
    worktrees
        .iter()
        .map(|worktree| worktree.line.row.as_str())
        .collect()
}

/// Something of the list that can be selected: a tile, or the last line.
struct Selectable {
    id: String,
    /// The rows it can open.
    opens: Vec<String>,
    /// The row it opens when it is selected.
    opens_first: String,
}
