//! The list of the stamps: what I wrote on the code of the changes of a workspace, wherever it is now, and where I am in it.

use std::cmp::Ordering;

use komrade_hq_shell::{ChangeRef, FilePath, RowId, SessionName};
use komrade_kernel::{Address, SessionAddress, SessionId, WorkspaceAddress};
use komrade_review_api::{
    Place, ResolvedBy, Sits, Span, StampKind, Stands, ThreadNow, Threads, WrittenText,
};

use crate::answers::Talk;
use crate::drafting::path_of;
use crate::files::below;
use crate::ring::Ring;
use crate::view::{FileView, Fold, Missing};

/// Who can be sent what I write on the code of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agents {
    pub row: RowId,
    /// None when no workspace has the change.
    pub workspace: Option<WorkspaceAddress>,
    pub sessions: Vec<SessionName>,
}

impl Agents {
    /// The address of `session`, or that of the workspace. None when that is not there.
    pub(crate) fn address_of(&self, session: Option<&SessionId>) -> Option<Address> {
        let workspace = self.workspace.clone()?;
        let Some(session) = session else {
            return Some(Address::Workspace { workspace });
        };
        let session = self.sessions.iter().find(|it| it.id == *session)?;
        let session = komrade_kernel::SessionName::new(&session.name).ok()?;
        let SessionAddress { session, workspace } = SessionAddress { session, workspace };
        Some(Address::Session { session, workspace })
    }
}

/// What I do in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListCommand {
    /// Open it, or close it when it is open.
    Toggle,
    Close,
    Next,
    Previous,
    /// Go to the code of the row I am at, or show or hide what is resolved.
    Choose,
    /// The same at `at`, which I clicked.
    ChooseAt(ListAt),
    /// Take the stamp of the row I am at off, or resolve it once it was sent. For one that is resolved, ask again.
    TakeOff,
    /// Ask again for what `at` is, which is resolved.
    AskAgain(ListAt),
    /// Change my words of the row I am at.
    WriteWords,
    /// Send to this session from now on, or to the workspace.
    SendTo(Option<SessionId>),
    /// A key that does nothing while the list has the keys, or while I go on typing words whose field closed by itself.
    Nothing,
}

impl ListCommand {
    /// Whether it goes on while I hold its key.
    pub fn repeats(&self) -> bool {
        matches!(self, Self::Next | Self::Previous)
    }
}

/// A row of the list that I can be at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListAt {
    Thread {
        change: ChangeRef,
        thread: u32,
    },
    /// The line that those that are resolved are under.
    Resolved,
}

/// What I wrote on the code, as the window says it next to the code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StampsView {
    /// How many were not sent, in every change of the row.
    pub not_sent: usize,
    /// How many are on their way, and nobody said yet how that ended.
    pub on_their_way: usize,
    /// How many an agent answered, which wait for me.
    pub answered: usize,
    /// The files that have some of them.
    pub in_files: Vec<StampedFile>,
    /// Whether the list has something to show.
    pub are_there: bool,
    pub list: Option<StampList>,
    /// The ring of the stamps, from the press that opens it on.
    pub ring: Option<Ring>,
}

impl StampsView {
    /// How many were not sent of `file` of the tree at the side.
    pub fn not_sent_in(&self, file: &FileView) -> usize {
        // The same change lists its files under its repository, or without that.
        let is_it = |it: &&StampedFile| {
            it.path == file.path_in_repository
                && (file.path == it.path || file.path == below(&it.repository, &it.path))
        };
        self.in_files.iter().find(is_it).map_or(0, |it| it.not_sent)
    }
}

/// A file with stamps that were not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StampedFile {
    /// What the repository of its change is called among the others.
    pub repository: String,
    /// Its path there.
    pub path: FilePath,
    pub not_sent: usize,
}

/// The list while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StampList {
    pub rows: Vec<ListRow>,
    /// Where I am among them.
    pub at: Option<usize>,
    /// Whether something can be sent.
    pub can_send: bool,
    /// Who it goes to. None when no workspace has the change.
    pub workspace: Option<WorkspaceAddress>,
    /// The sessions that it can go to instead, each with whether I picked it.
    pub sessions: Vec<(SessionName, Picked)>,
    /// The field for my words, in the row of what they are about.
    pub words: Option<ListWords>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picked {
    Yes,
    No,
}

/// The field for my words in a row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListWords {
    pub change: ChangeRef,
    pub thread: u32,
    pub key: u64,
    /// What it starts with.
    pub words: WrittenText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListRow {
    /// What the rows after it are of, when there are several changes.
    Change(String),
    Stamp(Box<StampRow>),
    /// How many are resolved, and whether they are shown under it.
    Resolved {
        count: usize,
        fold: Fold,
    },
}

/// A stamp or words of mine in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StampRow {
    pub change: ChangeRef,
    pub thread: u32,
    pub number: u32,
    /// None for words alone.
    pub kind: Option<StampKind>,
    pub words: Option<WrittenText>,
    /// The path of its file in its repository.
    pub path: FilePath,
    pub place: RowPlace,
    /// The first of the code that it was written on.
    pub code: String,
    pub stands: RowStands,
    /// The last answer, when it waits for me and the code has no line to read it under.
    pub answer: Option<WrittenText>,
}

/// Where the code of a row is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowPlace {
    At(Place),
    /// Its text is another one now.
    Outdated,
    /// It is not there any more.
    Gone,
    /// Its file was not read.
    NotKnown,
    /// The diff of its change is too large, so nothing on it has a place.
    DiffTooLarge,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowStands {
    NotSent,
    /// Its file could not be read, so nothing of its change was sent.
    HoldsUp,
    OnItsWay,
    Sent,
    /// An agent answered it, and it waits for me.
    Answered,
    /// I wrote back, and that was not sent.
    ReplyNotSent,
    /// I wrote back, and that is being sent.
    ReplyOnItsWay,
    ResolvedByMe,
    /// The name of the session, while it is there.
    ResolvedBy(Option<String>),
    ResolvedItself,
}

impl StampList {
    /// Whether the field for my words is in `row`.
    pub fn writes_in(&self, row: &StampRow) -> bool {
        let words = self.words.as_ref();
        words.is_some_and(|it| (&it.change, it.thread) == (&row.change, row.thread))
    }
}

impl RowStands {
    pub fn is_resolved(&self) -> bool {
        match self {
            Self::ResolvedByMe | Self::ResolvedBy(_) | Self::ResolvedItself => true,
            Self::NotSent
            | Self::HoldsUp
            | Self::OnItsWay
            | Self::Sent
            | Self::Answered
            | Self::ReplyNotSent
            | Self::ReplyOnItsWay => false,
        }
    }
}

/// Where I am in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listed {
    /// The row whose changes it is of.
    pub(crate) row: RowId,
    pub(crate) at: Option<ListAt>,
    /// Where that was among the rows, for when it goes.
    pub(crate) was: usize,
    pub(crate) resolved: Fold,
    /// How the row I am at stood when I last saw it.
    seen: Option<RowStands>,
    /// What I took off or asked again for last. I know that it goes.
    took_off: Option<ListAt>,
    under_me: UnderMe,
}

/// Whether the row I am at is the one that I came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnderMe {
    WhatICameTo,
    /// That one went, or was resolved, without me. A key that I press now is meant for it.
    Another,
}

impl Listed {
    pub(crate) fn new(row: RowId) -> Self {
        Self {
            row,
            at: None,
            was: 0,
            resolved: Fold::Collapsed,
            seen: None,
            took_off: None,
            under_me: UnderMe::WhatICameTo,
        }
    }

    /// I did something that nobody types.
    pub(crate) fn i_am_here(&mut self) {
        self.under_me = UnderMe::WhatICameTo;
    }

    /// Goes to `at`.
    pub(crate) fn be_at(&mut self, at: ListAt) {
        self.at = Some(at);
        self.seen = None;
        self.i_am_here();
    }

    /// Whether another row came under me since I last did something here. It says so once: then I have seen it.
    pub(crate) fn has_another_under_me(&mut self) -> bool {
        std::mem::replace(&mut self.under_me, UnderMe::WhatICameTo) == UnderMe::Another
    }

    /// I took off what I am at, or asked again for it.
    pub(crate) fn takes_off(&mut self) {
        self.took_off.clone_from(&self.at);
    }

    /// That was not done.
    pub(crate) fn stays(&mut self) {
        self.took_off = None;
    }

    /// Goes to the row before the one I am at, or to the one after it. It ends at the first and at the last one.
    pub(crate) fn step(&mut self, rows: &[ListRow], toward: Toward) {
        // Also at an end: I saw where I am.
        self.i_am_here();
        let places = places(rows);
        let here = self.index_in(&places);
        let next = match toward {
            Toward::Next => here.map_or(0, |here| here + 1),
            Toward::Previous => here.map_or(0, |here| here.saturating_sub(1)),
        };
        if let Some((_, at)) = places.get(next) {
            self.be_at(at.clone());
            self.was = next;
        }
    }

    /// Keeps me at the row I was at, or at the one that came in its place, and says which of `rows` that is.
    pub(crate) fn settle(&mut self, rows: &[ListRow]) -> Option<usize> {
        let places = places(rows);
        let same = self.index_in(&places);
        let here = same.or_else(|| Some(self.was.min(places.len().checked_sub(1)?)));
        let found = here.and_then(|here| places.get(here));
        let stands = found.and_then(|(row, _)| match &rows[*row] {
            ListRow::Stamp(row) => Some(row.stands.clone()),
            ListRow::Change(_) | ListRow::Resolved { .. } => None,
        });
        let is_resolved = |it: &Option<RowStands>| it.as_ref().map(RowStands::is_resolved);
        let was_there = self.at.is_some();
        let is_another = match same {
            Some(_) => self.seen.is_some() && is_resolved(&self.seen) != is_resolved(&stands),
            None => was_there,
        };
        if is_another && self.took_off.take() != self.at {
            self.under_me = UnderMe::Another;
        }
        self.was = here.unwrap_or_default();
        self.at = found.map(|(_, at)| at.clone());
        self.seen = stands;
        found.map(|(row, _)| *row)
    }

    fn index_in(&self, places: &[(usize, ListAt)]) -> Option<usize> {
        let at = self.at.as_ref()?;
        places.iter().position(|(_, it)| it == at)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Toward {
    Next,
    Previous,
}

/// The rows that I can be at, each with where it is among `rows`.
fn places(rows: &[ListRow]) -> Vec<(usize, ListAt)> {
    let rows = rows.iter().enumerate();
    let places = rows.filter_map(|(at, row)| {
        let place = match row {
            ListRow::Change(_) => return None,
            ListRow::Stamp(row) => ListAt::Thread {
                change: row.change.clone(),
                thread: row.thread,
            },
            ListRow::Resolved { .. } => ListAt::Resolved,
        };
        Some((at, place))
    });
    places.collect()
}

/// What I wrote on a change, with what the list needs to put it in order.
pub(crate) struct OnChange<'a> {
    pub(crate) change: &'a ChangeRef,
    /// What it is called among the others.
    pub(crate) name: String,
    pub(crate) threads: &'a Threads,
    /// Its files, in the order that the code shows them.
    pub(crate) files: Vec<FilePath>,
    /// Why it shows none.
    pub(crate) missing: Option<Missing>,
    /// The number of the one that held up its message.
    pub(crate) holds_up: Option<u32>,
}

/// The rows of `changes`: what is open of each in the order of the code, and what is resolved under one line.
pub(crate) fn rows(changes: &[OnChange<'_>], sessions: &[SessionName], fold: Fold) -> Vec<ListRow> {
    let mut rows = Vec::new();
    let mut resolved = Vec::new();
    for on in changes {
        let Threads::Ready { threads } = on.threads else {
            continue;
        };
        let mut threads: Vec<&ThreadNow> = threads.iter().collect();
        threads.sort_by(|one, other| on.in_the_code(one, other));
        let of_it = threads.into_iter().map(|it| on.row(it, sessions));
        let (done, open): (Vec<_>, Vec<_>) = of_it.partition(|it| it.stands.is_resolved());
        if changes.len() > 1 && !open.is_empty() {
            rows.push(ListRow::Change(on.name.clone()));
        }
        rows.extend(open.into_iter().map(|it| ListRow::Stamp(Box::new(it))));
        resolved.extend(done);
    }
    if !resolved.is_empty() {
        let count = resolved.len();
        rows.push(ListRow::Resolved { count, fold });
        match fold {
            Fold::Expanded => {
                rows.extend(resolved.into_iter().map(|it| ListRow::Stamp(Box::new(it))));
            }
            Fold::Collapsed => {}
        }
    }
    rows
}

impl OnChange<'_> {
    fn row(&self, it: &ThreadNow, sessions: &[SessionName]) -> StampRow {
        let comment = &it.thread.comment;
        let written = &it.thread.written;
        let lines = written.old.as_ref().or(written.new.as_ref());
        let talk = Talk::of(&it.thread);
        let last = it.thread.replies.last();
        StampRow {
            change: self.change.clone(),
            thread: it.thread.id,
            number: comment.number,
            kind: comment.stamp.as_ref().map(|stamp| stamp.kind),
            words: comment.words.as_ref().map(|words| words.text.clone()),
            path: path_of(it),
            place: match &it.sits {
                Sits::At { place, .. } => RowPlace::At(place.clone()),
                Sits::Outdated { .. } => RowPlace::Outdated,
                Sits::Gone { .. } => RowPlace::Gone,
                Sits::NotKnown => match self.missing {
                    Some(Missing::TooLarge) => RowPlace::DiffTooLarge,
                    Some(
                        Missing::NotSaid
                        | Missing::NoPullRequest
                        | Missing::NoBase
                        | Missing::Fetching
                        | Missing::Unavailable(_)
                        | Missing::Unreadable,
                    )
                    | None => RowPlace::NotKnown,
                },
            },
            answer: match (talk, &it.sits) {
                (Talk::WaitsForMe, Sits::Outdated { .. } | Sits::Gone { .. } | Sits::NotKnown) => {
                    last.map(|reply| reply.words.text.clone())
                }
                (Talk::WaitsForMe, Sits::At { .. })
                | (
                    Talk::Nothing | Talk::MineNotSent | Talk::MineOnItsWay | Talk::WithTheAgent,
                    _,
                ) => None,
            },
            code: lines.map_or_else(String::new, |it| first_of(it.span, &it.text.0)),
            stands: match &it.thread.stands {
                Stands::NotSent if self.holds_up == Some(comment.number) => RowStands::HoldsUp,
                Stands::NotSent => RowStands::NotSent,
                Stands::OnItsWay => RowStands::OnItsWay,
                Stands::Sent { .. } => match talk {
                    Talk::WaitsForMe => RowStands::Answered,
                    Talk::MineNotSent => RowStands::ReplyNotSent,
                    Talk::MineOnItsWay => RowStands::ReplyOnItsWay,
                    Talk::Nothing | Talk::WithTheAgent => RowStands::Sent,
                },
                Stands::Resolved { by, .. } => match by {
                    ResolvedBy::Me => RowStands::ResolvedByMe,
                    ResolvedBy::Session(id) => {
                        let session = sessions.iter().find(|it| it.id == *id);
                        RowStands::ResolvedBy(session.map(|it| it.name.clone()))
                    }
                    ResolvedBy::Itself => RowStands::ResolvedItself,
                },
            },
        }
    }

    /// Which of two comes first in the code. One that has no place now is where it was written.
    fn in_the_code(&self, one: &ThreadNow, other: &ThreadNow) -> Ordering {
        let key = |it: &ThreadNow| {
            let path = path_of(it);
            let file = self.files.iter().position(|at| *at == path);
            let written = &it.thread.written;
            let span = match &it.sits {
                Sits::At { place, .. } => place.new.or(place.old),
                Sits::Outdated { .. } | Sits::Gone { .. } | Sits::NotKnown => written
                    .new
                    .as_ref()
                    .or(written.old.as_ref())
                    .map(|it| it.span),
            };
            let from = span.map(|it| (it.start, it.columns.map_or(0, |columns| columns.first)));
            let file = file.unwrap_or(usize::MAX);
            (file, path.to_string(), from, it.thread.comment.number)
        };
        key(one).cmp(&key(other))
    }
}

/// The first line that a comment is on, or the part of it, without the blanks around it.
fn first_of(span: Span, lines: &[String]) -> String {
    let Some(line) = lines.first() else {
        return String::new();
    };
    let Some(columns) = span.columns else {
        return line.trim().to_owned();
    };
    let from = columns.first.saturating_sub(1) as usize;
    let to = match span.count {
        0 | 1 => columns.last as usize,
        _ => usize::MAX,
    };
    let part = line.chars().skip(from).take(to.saturating_sub(from));
    part.collect::<String>().trim().to_owned()
}
