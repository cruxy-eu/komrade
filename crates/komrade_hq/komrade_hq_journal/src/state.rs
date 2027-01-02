//! What the journal shows, and where I am in it.

use std::num::NonZeroU64;
use std::sync::Arc;

use komrade_control_api::{RunId, StreamMessage};
use komrade_hq_shell::{ChangeRef, SentBy};
use komrade_journal_api::{Entry, JournalChange, Keeping, Tail};
use komrade_kernel::{EntryId, SessionAddress, SessionId, WorkspaceAddress};

use crate::conversation::Conversation;
use crate::filter::{Column, Filter, Menu, Shown};
use crate::ways::Way;

/// A message of the live stream of the journal.
pub type JournalMessage = StreamMessage<Tail, JournalChange>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalInput {
    /// The stream brought a message.
    Said(JournalMessage),
    /// The place came to the front, or left it.
    InSight(Sight),
    Command(JournalCommand),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sight {
    #[default]
    Away,
    InFront,
}

/// Something that I do in the journal. The next entry is the one below, which happened before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalCommand {
    Next,
    Previous,
    /// I pressed the entry with this number: it opens, or closes when it is open.
    Press(NonZeroU64),
    /// Opens the entry with this number, which is in the conversation that I read.
    OpenEntry(NonZeroU64),
    OpenOrClose,
    /// Closes the entry, and leaves it once it is closed.
    Leave,
    GoToTheNewest,
    GoTo(Way),
    /// The list was scrolled there.
    Scrolled(ReadingAt),
    Show(Shown),
    /// Shows everything in place of the facts, or the facts again.
    ShowTheOther,
    /// Goes to the field of the words.
    GoToWords,
    /// These are the words in the field now.
    FilterByWords(String),
    /// Goes from the field to the first entry that has the words.
    KeepWords,
    /// Empties the field, and leaves it once it is empty.
    DropWords,
    /// The keys went from the field to something else.
    LeaveWords,
    OpenMenu(Column),
    NextLine,
    PreviousLine,
    /// Chooses the line of the menu that I am at.
    ChooseTheLine,
    /// I pressed the line at this place in the menu.
    PressLine(usize),
    CloseMenu,
    /// Filters by nothing any more.
    Widen,
}

impl JournalCommand {
    pub fn sent_by(&self) -> SentBy {
        match self {
            Self::Scrolled(_) => SentBy::TheView,
            Self::Next
            | Self::Previous
            | Self::Press(_)
            | Self::OpenOrClose
            | Self::Leave
            | Self::GoToTheNewest
            | Self::OpenEntry(_)
            | Self::GoTo(_)
            | Self::Show(_)
            | Self::ShowTheOther
            | Self::GoToWords
            | Self::FilterByWords(_)
            | Self::KeepWords
            | Self::DropWords
            | Self::LeaveWords
            | Self::OpenMenu(_)
            | Self::NextLine
            | Self::PreviousLine
            | Self::ChooseTheLine
            | Self::PressLine(_)
            | Self::CloseMenu
            | Self::Widen => SentBy::Me,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalEvent {
    /// I want to go to this workspace.
    WorkspaceAsked(WorkspaceAddress),
    /// I want to go to this session of this workspace.
    SessionAsked {
        workspace: WorkspaceAddress,
        session: SessionId,
    },
    /// I want to go to whoever sent a message. Only how they were called then is known.
    SenderAsked(SessionAddress),
    /// I want to see this change.
    ChangesAsked(ChangeRef),
    /// I went to the field of the words.
    FieldEntered,
    FieldLeft,
}

/// Which part of the list I read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReadingAt {
    /// The newest entry is on the screen.
    #[default]
    TheNewest,
    FurtherDown,
}

/// What the place shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalView {
    /// Those that the filter lets in, the newest first. Missing until the daemon said what there is. It is the same value for as long as
    /// they are.
    pub entries: Option<Arc<Vec<Entry>>>,
    pub selected: Option<Selected>,
    /// It stays as it is while I am elsewhere.
    pub filter: Filter,
    pub menu: Option<Menu>,
    /// How many came while I read, and are not listed yet.
    pub came: usize,
    pub older: Older,
    pub keeping: Keeping,
    pub reading_at: ReadingAt,
    /// Another number each time that the list goes to its newest entry by itself.
    pub went_to_the_newest: u64,
}

impl JournalView {
    /// The place among the entries of the one that I am at.
    pub fn place(&self) -> Option<usize> {
        self.selected.as_ref().map(|it| it.place)
    }

    pub fn open(&self) -> Option<&OpenView> {
        self.selected.as_ref()?.open.as_ref()
    }
}

/// The entry that I am at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    /// Its place among those that are listed.
    pub place: usize,
    /// What is shown of it next to the list, while it is open.
    pub open: Option<OpenView>,
}

/// The entry that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenView {
    pub entry: Entry,
    pub kept: Kept,
    /// What was written around it, of what had happened when I came to it.
    pub conversation: Option<Conversation>,
    pub ways: Vec<Way>,
}

/// Whether an entry is kept, as far as the daemon says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    /// It is, and this names it for good.
    As(EntryId),
    /// The journal is not kept now, and the entry is of this run: its number may be given again.
    PerhapsNot,
    /// The daemon says it in a way that this app does not know.
    NotKnown,
}

/// Whether the journal had entries before those that the daemon sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Older {
    None,
    NotListed,
}

/// The entry that I am at, by its number.
#[derive(Debug, Clone, Copy)]
struct At {
    number: NonZeroU64,
    panel: Panel,
    /// The number of the newest entry as I came to it. Its conversation goes as far, so nothing moves in it as I read.
    until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Panel {
    Closed,
    Open,
}

impl Panel {
    fn turned(self) -> Self {
        match self {
            Self::Closed => Self::Open,
            Self::Open => Self::Closed,
        }
    }
}

/// The state of the journal in one window.
#[derive(Debug, Default)]
pub struct JournalState {
    sight: Sight,
    /// What the daemon said last, of this run of it.
    said: Option<(RunId, Tail)>,
    /// While I read, the number of the newest entry that is listed.
    holds_at: Option<u64>,
    at: Option<At>,
    view: JournalView,
}

impl Default for JournalView {
    fn default() -> Self {
        Self {
            entries: None,
            selected: None,
            filter: Filter::default(),
            menu: None,
            came: 0,
            older: Older::None,
            keeping: Keeping::Kept,
            reading_at: ReadingAt::TheNewest,
            went_to_the_newest: 0,
        }
    }
}

impl JournalState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn view(&self) -> &JournalView {
        &self.view
    }

    pub fn handle(&mut self, input: JournalInput) -> Vec<JournalEvent> {
        match input {
            JournalInput::Said(message) => match self.sight {
                Sight::InFront => self.takes_in(message),
                // It was on its way when I left.
                Sight::Away => {}
            },
            JournalInput::InSight(sight) => {
                if sight != self.sight {
                    self.sight = sight;
                    self.said = None;
                    self.goes_to_the_newest();
                    self.lists();
                }
            }
            JournalInput::Command(command) => return self.runs(command).into_iter().collect(),
        }
        Vec::new()
    }

    fn takes_in(&mut self, message: JournalMessage) {
        match message {
            StreamMessage::Snapshot(now) | StreamMessage::Resync(now) => {
                self.begins_again(now.run, &now.state);
                self.said = Some((now.run, now.state));
            }
            StreamMessage::Change(change) => {
                let Some((_, tail)) = &mut self.said else {
                    return;
                };
                tail.apply(change.change);
            }
        }
        self.lists();
        // What I read may be gone with it.
        self.holds_still();
    }

    /// Lets go of what I am at where its number now is that of something else.
    fn begins_again(&mut self, run: RunId, tail: &Tail) {
        let Some((run_before, before)) = &self.said else {
            return;
        };
        if before.journal != tail.journal {
            self.goes_to_the_newest();
        } else if *run_before != run {
            // What the run before gave from here on was not kept.
            let from = tail.started;
            self.at.take_if(|at| at.number >= from);
            let last = from.get() - 1;
            self.holds_at = self.holds_at.map(|at| at.min(last));
            if let Some(at) = &mut self.at {
                at.until = at.until.min(last);
            }
        }
    }

    fn goes_to_the_newest(&mut self) {
        self.at = None;
        self.holds_at = None;
        self.view.reading_at = ReadingAt::TheNewest;
        self.view.went_to_the_newest += 1;
    }

    /// Lists what the daemon said, but for what came while I read.
    fn lists(&mut self) {
        let Some((_, tail)) = &self.said else {
            let before = std::mem::take(&mut self.view);
            self.view.went_to_the_newest = before.went_to_the_newest;
            self.view.filter = before.filter;
            return;
        };
        let filter = &self.view.filter;
        let entries = tail.entries.iter().rev();
        let let_in: Vec<&Entry> = entries.filter(|it| filter.lets_in(it)).collect();
        let is_listed = |at: u64| move |it: &&&Entry| it.number.get() <= at;
        // Once nothing is left of what I read, there is nothing to hold still.
        self.holds_at
            .take_if(|at| !let_in.iter().any(|it| is_listed(*at)(&it)));
        let listed: Vec<Entry> = match self.holds_at {
            Some(at) => let_in
                .iter()
                .filter(is_listed(at))
                .copied()
                .cloned()
                .collect(),
            None => let_in.iter().copied().cloned().collect(),
        };
        self.view.came = let_in.len() - listed.len();
        self.view.keeping = tail.keeping.clone();
        let first = tail.entries.front();
        self.view.older = match first.is_some_and(|it| it.number > NonZeroU64::MIN) {
            true => Older::NotListed,
            false => Older::None,
        };
        if self.view.entries.as_deref() != Some(&listed) {
            self.view.entries = Some(Arc::new(listed));
        }
        self.points();
    }

    /// Says where the entry is that I am at, and what is open of it. I am at none that is listed no more.
    fn points(&mut self) {
        let entries = self.view.entries.as_deref().map_or(&[][..], Vec::as_slice);
        let selected = self.at.and_then(|at| {
            let place = entries.iter().position(|it| it.number == at.number)?;
            let open = match at.panel {
                Panel::Closed => None,
                Panel::Open => Some(OpenView {
                    kept: self.kept(&entries[place]),
                    conversation: self.conversation(&entries[place]),
                    ways: Way::of(&entries[place]),
                    entry: entries[place].clone(),
                }),
            };
            Some(Selected { place, open })
        });
        if selected.is_none() {
            self.at = None;
        }
        self.view.selected = selected;
    }

    fn conversation(&self, entry: &Entry) -> Option<Conversation> {
        let (_, tail) = self.said.as_ref()?;
        let until = self.at?.until;
        let had_happened = |it: &&Entry| it.number.get() <= until;
        Conversation::of(entry, tail.entries.iter().filter(had_happened))
    }

    fn kept(&self, entry: &Entry) -> Kept {
        let Some((_, tail)) = &self.said else {
            return Kept::NotKnown;
        };
        let id = || Kept::As(EntryId::new(tail.journal.clone(), entry.number));
        // The daemon goes on from what it read in the archive.
        if entry.number < tail.started {
            return id();
        }
        match tail.keeping {
            Keeping::Kept => id(),
            Keeping::NotKept { .. } => Kept::PerhapsNot,
            Keeping::Unknown => Kept::NotKnown,
        }
    }

    fn runs(&mut self, command: JournalCommand) -> Option<JournalEvent> {
        match command {
            JournalCommand::Next => self.goes_by(|at| at.saturating_add(1)),
            JournalCommand::Previous => self.goes_by(|at| at.saturating_sub(1)),
            JournalCommand::Press(number) => {
                let before = self.at.filter(|at| at.number == number);
                let panel = before.map_or(Panel::Open, |at| at.panel.turned());
                self.comes_to(number, panel);
            }
            JournalCommand::OpenOrClose => {
                if let Some(at) = &mut self.at {
                    at.panel = at.panel.turned();
                }
            }
            JournalCommand::Leave => {
                self.at = self.at.and_then(|at| match at.panel {
                    Panel::Open => Some(At {
                        panel: Panel::Closed,
                        ..at
                    }),
                    Panel::Closed => None,
                });
            }
            JournalCommand::GoToTheNewest => self.goes_to_the_newest(),
            JournalCommand::OpenEntry(number) => {
                self.lets_in(number);
                self.comes_to(number, Panel::Open);
                self.lists();
            }
            JournalCommand::GoTo(way) => return self.leads(way),
            JournalCommand::Scrolled(reading_at) => self.view.reading_at = reading_at,
            JournalCommand::Show(shown) => self.filters(|filter| filter.shows(shown)),
            JournalCommand::ShowTheOther => self.filters(|filter| {
                filter.shows(match filter.shown {
                    Shown::Facts => Shown::Everything,
                    Shown::Everything => Shown::Facts,
                });
            }),
            JournalCommand::GoToWords => {
                self.view.menu = None;
                self.holds_still();
                return Some(JournalEvent::FieldEntered);
            }
            JournalCommand::FilterByWords(words) => self.filters(|filter| filter.words = words),
            JournalCommand::KeepWords => {
                self.goes_by(|at| at);
                self.holds_still();
                return Some(JournalEvent::FieldLeft);
            }
            JournalCommand::DropWords => {
                if self.view.filter.words.is_empty() {
                    return Some(JournalEvent::FieldLeft);
                }
                self.filters(|filter| filter.words.clear());
            }
            JournalCommand::LeaveWords => return Some(JournalEvent::FieldLeft),
            JournalCommand::OpenMenu(column) => {
                let entries = self.said.iter().flat_map(|(_, tail)| &tail.entries);
                self.view.menu = Some(self.view.filter.menu(column, entries));
            }
            JournalCommand::NextLine => self.goes_to_a_line(|at| at.saturating_add(1)),
            JournalCommand::PreviousLine => self.goes_to_a_line(|at| at.saturating_sub(1)),
            JournalCommand::ChooseTheLine => {
                let at = self.view.menu.as_ref().map(|it| it.at);
                at.into_iter().for_each(|at| self.chooses(at));
            }
            JournalCommand::PressLine(at) => self.chooses(at),
            JournalCommand::CloseMenu => self.view.menu = None,
            JournalCommand::Widen => self.filters(|filter| *filter = filter.widened()),
        }
        self.holds_still();
        None
    }

    /// Filters by something else, which lists the newest of it.
    fn filters(&mut self, change: impl FnOnce(&mut Filter)) {
        change(&mut self.view.filter);
        self.view.menu = None;
        self.goes_to_the_newest();
    }

    /// Lists the entry `number`: what of the filter leaves it out gives way, and it waits no longer.
    fn lets_in(&mut self, number: NonZeroU64) {
        let entries = self.said.iter().flat_map(|(_, tail)| &tail.entries);
        let Some(entry) = entries.into_iter().find(|it| it.number == number) else {
            return;
        };
        let filter = &mut self.view.filter;
        if !filter.lets_in(entry) {
            *filter = filter.widened();
        }
        if !filter.lets_in(entry) {
            filter.shows(Shown::Everything);
        }
        self.holds_at = self.holds_at.map(|at| at.max(number.get()));
    }

    fn goes_to_a_line(&mut self, to: impl Fn(usize) -> usize) {
        if let Some(menu) = &mut self.view.menu {
            menu.at = to(menu.at).min(menu.lines.len().saturating_sub(1));
        }
    }

    fn chooses(&mut self, line: usize) {
        let Some(menu) = self.view.menu.take() else {
            return;
        };
        if let Some(choice) = menu.lines.into_iter().nth(line) {
            self.filters(|filter| filter.chooses(menu.column, choice));
        }
    }

    /// Goes to the entry whose place `to` makes of the one that I am at, or to the first one when I am at none.
    fn goes_by(&mut self, to: impl Fn(usize) -> usize) {
        let entries = self.view.entries.as_deref().map_or(&[][..], Vec::as_slice);
        let last = entries.len().saturating_sub(1);
        let place = self.view.place().map_or(0, |at| to(at).min(last));
        let panel = self.at.map_or(Panel::Closed, |at| at.panel);
        match entries.get(place).map(|it| it.number) {
            Some(number) => self.comes_to(number, panel),
            None => self.at = None,
        }
    }

    fn comes_to(&mut self, number: NonZeroU64, panel: Panel) {
        let newest = self.said.as_ref().and_then(|(_, tail)| tail.entries.back());
        self.at = Some(At {
            number,
            panel,
            until: newest.map_or(0, |it| it.number.get()),
        });
    }

    /// Nothing moves under me while I am at an entry, further down or in a menu, and what came is listed once I am not.
    fn holds_still(&mut self) {
        let reads = match self.view.reading_at {
            ReadingAt::TheNewest => self.at.is_some() || self.view.menu.is_some(),
            ReadingAt::FurtherDown => true,
        };
        if !reads {
            self.holds_at = None;
            self.lists();
            return;
        }
        if self.holds_at.is_none() {
            let entries = self.view.entries.as_ref();
            let newest = entries.and_then(|it| it.first());
            self.holds_at = newest.map(|it| it.number.get());
        }
        self.points();
    }

    pub(crate) fn is_in_front(&self) -> bool {
        match self.sight {
            Sight::InFront => true,
            Sight::Away => false,
        }
    }

    pub(crate) fn is_narrowed(&self) -> bool {
        self.view.filter.is_narrowed()
    }

    pub(crate) fn lists_something(&self) -> bool {
        let entries = self.view.entries.as_ref();
        entries.is_some_and(|it| !it.is_empty())
    }

    pub(crate) fn is_at_an_entry(&self) -> bool {
        self.view.selected.is_some()
    }

    /// What the app is asked when I go `way` from the entry that I am at.
    pub(crate) fn leads(&self, way: Way) -> Option<JournalEvent> {
        way.from(self.view.entries.as_ref()?.get(self.view.place()?)?)
    }
}
