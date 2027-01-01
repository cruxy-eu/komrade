//! What the journal shows, and where I am in it.

use std::num::NonZeroU64;
use std::sync::Arc;

use komrade_control_api::{RunId, StreamMessage};
use komrade_hq_shell::SentBy;
use komrade_journal_api::{Entry, JournalChange, Keeping, Tail};
use komrade_kernel::{EntryId, WorkspaceAddress};

use crate::class::Class;
use crate::words;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalCommand {
    Next,
    Previous,
    /// I pressed the entry with this number: it opens, or closes when it is open.
    Press(NonZeroU64),
    OpenOrClose,
    /// Closes the entry, and leaves it once it is closed.
    Leave,
    GoToTheNewest,
    GoToWorkspace,
    /// The list was scrolled there.
    Scrolled(ReadingAt),
}

impl JournalCommand {
    pub fn sent_by(self) -> SentBy {
        match self {
            Self::Scrolled(_) => SentBy::TheView,
            Self::Next
            | Self::Previous
            | Self::Press(_)
            | Self::OpenOrClose
            | Self::Leave
            | Self::GoToTheNewest
            | Self::GoToWorkspace => SentBy::Me,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalEvent {
    /// I want to go to this workspace.
    WorkspaceAsked(WorkspaceAddress),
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
    /// The facts, the newest first. Missing until the daemon said what there is. It is the same value for as long as
    /// they are.
    pub entries: Option<Arc<Vec<Entry>>>,
    /// The place among them of the one that I am at.
    pub selected: Option<usize>,
    pub open: Option<OpenView>,
    /// How many came while I read, and are not listed yet.
    pub came: usize,
    pub older: Older,
    pub keeping: Keeping,
    pub reading_at: ReadingAt,
    /// Another number each time that the list goes to its newest entry by itself.
    pub went_to_the_newest: u64,
}

/// The entry that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenView {
    pub entry: Entry,
    pub kept: Kept,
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Panel {
    #[default]
    Closed,
    Open,
}

/// The state of the journal in one window.
#[derive(Debug, Default)]
pub struct JournalState {
    sight: Sight,
    /// What the daemon said last, of this run of it.
    said: Option<(RunId, Tail)>,
    /// While I read, the number of the newest entry that is listed.
    holds_at: Option<u64>,
    selected: Option<NonZeroU64>,
    panel: Panel,
    view: JournalView,
}

impl Default for JournalView {
    fn default() -> Self {
        Self {
            entries: None,
            selected: None,
            open: None,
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
            self.selected.take_if(|it| *it >= from);
            self.holds_at = self.holds_at.map(|at| at.min(from.get() - 1));
        }
    }

    fn goes_to_the_newest(&mut self) {
        self.selected = None;
        self.panel = Panel::Closed;
        self.holds_at = None;
        self.view.reading_at = ReadingAt::TheNewest;
        self.view.went_to_the_newest += 1;
    }

    /// Lists what the daemon said, but for what came while I read.
    fn lists(&mut self) {
        let Some((_, tail)) = &self.said else {
            let before = std::mem::take(&mut self.view);
            self.view.went_to_the_newest = before.went_to_the_newest;
            return;
        };
        let facts = || {
            let entries = tail.entries.iter().rev();
            entries.filter(|it| match Class::of(&it.kind) {
                Class::Fact => true,
                Class::Traffic => false,
            })
        };
        let is_listed = |at: u64| move |it: &&Entry| it.number.get() <= at;
        // Once nothing is left of what I read, there is nothing to hold still.
        self.holds_at
            .take_if(|at| !facts().any(|it| is_listed(*at)(&it)));
        let listed: Vec<Entry> = match self.holds_at {
            Some(at) => facts().filter(is_listed(at)).cloned().collect(),
            None => facts().cloned().collect(),
        };
        self.view.came = facts().count() - listed.len();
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

    /// Says where the selected entry is, and what is open of it. One that is listed no more is not selected.
    fn points(&mut self) {
        let entries = self.view.entries.as_deref().map_or(&[][..], Vec::as_slice);
        let selected = self.selected;
        let place = entries.iter().position(|it| Some(it.number) == selected);
        self.view.selected = place;
        if place.is_none() {
            self.selected = None;
            self.panel = Panel::Closed;
        }
        let entry = place.and_then(|at| entries.get(at));
        self.view.open = match self.panel {
            Panel::Closed => None,
            Panel::Open => entry.cloned().map(|entry| OpenView {
                kept: self.kept(&entry),
                entry,
            }),
        };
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
                let was_at_it = self.selected.replace(number) == Some(number);
                self.panel = match self.panel {
                    Panel::Open if was_at_it => Panel::Closed,
                    Panel::Open | Panel::Closed => Panel::Open,
                };
            }
            JournalCommand::OpenOrClose => {
                self.panel = match self.panel {
                    Panel::Closed => Panel::Open,
                    Panel::Open => Panel::Closed,
                };
            }
            JournalCommand::Leave => match self.panel {
                Panel::Open => self.panel = Panel::Closed,
                Panel::Closed => self.selected = None,
            },
            JournalCommand::GoToTheNewest => self.goes_to_the_newest(),
            JournalCommand::GoToWorkspace => {
                let workspace = self.workspace_of_the_selected();
                return workspace.map(JournalEvent::WorkspaceAsked);
            }
            JournalCommand::Scrolled(reading_at) => self.view.reading_at = reading_at,
        }
        self.holds_still();
        None
    }

    /// Goes to the entry whose place `to` makes of the one that I am at, or to the first one when I am at none.
    fn goes_by(&mut self, to: impl Fn(usize) -> usize) {
        let entries = self.view.entries.as_deref().map_or(&[][..], Vec::as_slice);
        let last = entries.len().saturating_sub(1);
        let place = self.view.selected.map_or(0, |at| to(at).min(last));
        self.selected = entries.get(place).map(|it| it.number);
    }

    /// Nothing moves under me while I am at an entry or further down, and what came is listed once I am not.
    fn holds_still(&mut self) {
        let reads = match self.view.reading_at {
            ReadingAt::TheNewest => self.selected.is_some(),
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

    pub(crate) fn lists_something(&self) -> bool {
        let entries = self.view.entries.as_ref();
        entries.is_some_and(|it| !it.is_empty())
    }

    pub(crate) fn is_at_an_entry(&self) -> bool {
        self.view.selected.is_some()
    }

    pub(crate) fn workspace_of_the_selected(&self) -> Option<WorkspaceAddress> {
        let entry = self.view.entries.as_ref()?.get(self.view.selected?)?;
        words::workspace_of(entry).cloned()
    }
}
