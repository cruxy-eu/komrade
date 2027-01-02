//! What was said under a stamp of mine: whether it waits for me, and what stands under its line while I read it.

use std::ops::Range;

use komrade_hq_prose::{Block, Html, Numbers, WebPage};
use komrade_hq_shell::{ChangeRef, FilePath};
use komrade_kernel::SessionId;
use komrade_review_api::{Place, Reply, ReplyBy, ReplyStands, Stands, Thread, Timestamp};
use komrade_review_diff::Layout;

use crate::all_files::HEAD_ROWS;
use crate::list::Agents;
use crate::selection::Side;
use crate::stamps::Asks;
use crate::view::{Code, DiffKey, DiffView, FilesView, Gutter};

/// What I do with the answers on the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerCommand {
    /// Open the one on the line that I marked, or on the code that I selected. Of several it opens the next one.
    Open,
    /// Open the one to the stamp `number` of `change`, which I clicked, or close it when it is open.
    Toggle {
        change: ChangeRef,
        number: u32,
    },
    Close,
    /// Open a page that somebody links to in one.
    OpenPage {
        page: WebPage,
    },
}

/// How a thread stands between me and the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Talk {
    /// Nobody said anything under it, or it is resolved.
    Nothing,
    /// An agent had the last word.
    WaitsForMe,
    /// I had it, and it was not sent.
    MineNotSent,
    /// I had it, and it is being sent.
    MineOnItsWay,
    /// I had it, and the agent has it.
    WithTheAgent,
}

impl Talk {
    pub(crate) fn of(thread: &Thread) -> Self {
        match thread.stands {
            Stands::Resolved { .. } => return Self::Nothing,
            Stands::NotSent | Stands::OnItsWay | Stands::Sent { .. } => {}
        }
        match thread.replies.last().map(|reply| &reply.by) {
            None => Self::Nothing,
            Some(ReplyBy::Session { .. } | ReplyBy::Unknown) => Self::WaitsForMe,
            Some(ReplyBy::Me(stands)) => match stands {
                ReplyStands::NotSent => Self::MineNotSent,
                ReplyStands::OnItsWay => Self::MineOnItsWay,
                ReplyStands::Sent { .. } => Self::WithTheAgent,
            },
        }
    }

    /// Whether there is something to read.
    pub fn is_there(self) -> bool {
        match self {
            Self::Nothing => false,
            Self::WaitsForMe | Self::MineNotSent | Self::MineOnItsWay | Self::WithTheAgent => true,
        }
    }
}

/// What was said under a stamp, while it is open under its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenAnswer {
    pub change: ChangeRef,
    /// The number of the stamp.
    pub number: u32,
    pub asks: Asks,
    pub under: UnderTheLine,
    /// The first one first.
    pub says: Vec<Said>,
    of: MadeOf,
}

/// Where an open answer is in the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnderTheLine {
    /// The last row that the code shows of what its stamp is on.
    pub row: usize,
    /// The side of the code that its words are on.
    pub side: Side,
    /// The numbers beside the code there.
    pub gutter: Gutter,
}

/// One thing that was said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// Its number within the change.
    pub number: u32,
    pub by: SaidBy,
    pub at: Timestamp,
    pub text: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaidBy {
    /// Me, and how that stands.
    Me(ReplyStands),
    /// The name of the agent, while its session is known.
    Agent(Option<String>),
    /// Somebody that this app does not know.
    Somebody,
}

/// What an open answer was made of. As long as that stays, so does the answer: the code is not laid out for it again.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MadeOf {
    code: Option<DiffKey>,
    place: Place,
    replies: Vec<Reply>,
    names: Vec<Option<String>>,
}

impl OpenAnswer {
    /// What is open under `stamp`, which is of `thread`, in the code of `files`. None when that code does not show any
    /// of its lines. `before` is the one that was open last.
    pub(crate) fn of(
        files: &FilesView,
        thread: &Thread,
        stamp: Stamped<'_>,
        agents: Option<&Agents>,
        before: Option<&Self>,
    ) -> Option<Self> {
        let name = |by: &ReplyBy| match by {
            ReplyBy::Session { session } => agents.and_then(|it| name_of(it, session)),
            ReplyBy::Me(_) | ReplyBy::Unknown => None,
        };
        let of = MadeOf {
            code: files.code.key(),
            place: stamp.place.clone(),
            replies: thread.replies.clone(),
            names: thread.replies.iter().map(|it| name(&it.by)).collect(),
        };
        let number = thread.comment.number;
        let is_the_same = |it: &&Self| {
            (&it.change, it.number, &it.of) == (stamp.change, number, &of) && of.code.is_some()
        };
        if let Some(before) = before.filter(is_the_same) {
            return Some(before.clone());
        }
        let says = thread.replies.iter().map(|reply| Said {
            number: reply.number,
            by: match &reply.by {
                ReplyBy::Me(stands) => SaidBy::Me(stands.clone()),
                ReplyBy::Session { .. } => SaidBy::Agent(name(&reply.by)),
                ReplyBy::Unknown => SaidBy::Somebody,
            },
            at: reply.at,
            text: komrade_hq_prose::read(
                reply.words.text.as_str(),
                &Numbers::default(),
                Html::LeavesItsText,
            ),
        });
        Some(Self {
            change: stamp.change.clone(),
            number,
            asks: stamp.asks,
            under: under_the_line(files, stamp.change, stamp.path, stamp.place)?,
            says: says.collect(),
            of,
        })
    }
}

/// A stamp on the code, as an open answer needs it.
#[derive(Clone, Copy)]
pub(crate) struct Stamped<'a> {
    pub(crate) change: &'a ChangeRef,
    pub(crate) path: &'a FilePath,
    pub(crate) place: &'a Place,
    pub(crate) asks: Asks,
}

/// How the agent in `session` is called: by its workspace while it is the only one there.
fn name_of(agents: &Agents, session: &SessionId) -> Option<String> {
    let found = agents.sessions.iter().find(|it| it.id == *session)?;
    match (&agents.workspace, agents.sessions.len()) {
        (Some(workspace), 1) => Some(workspace.to_string()),
        (Some(_) | None, _) => Some(found.name.clone()),
    }
}

/// Where the lines of `place` in the file at `path` of `change` end in the code of `files`: at the last one that it shows.
pub(crate) fn under_the_line(
    files: &FilesView,
    change: &ChangeRef,
    path: &FilePath,
    place: &Place,
) -> Option<UnderTheLine> {
    match &files.code {
        Code::NoFile => None,
        Code::File(diff) => {
            let is_it =
                files.change.as_ref() == Some(change) && diff.head.path_in_repository == *path;
            is_it.then(|| in_a_file(diff, 0, place))?
        }
        Code::AllFiles(all) => {
            let file = all.find(change, path)?;
            let first = all.first_row(file)? + HEAD_ROWS;
            in_a_file(&all.lay_out(file)?, first, place)
        }
    }
}

/// The same in `diff`, whose first line is the row `first` of the code.
fn in_a_file(diff: &DiffView, first: usize, place: &Place) -> Option<UnderTheLine> {
    if diff.head.fold.is_collapsed() {
        return None;
    }
    let last_on = |side: Side, span: Option<komrade_review_api::Span>| {
        let span = span?;
        let on_it = span.start..span.start + span.count.max(1);
        let lines = diff.lines().enumerate();
        let shown = lines.filter_map(|(line, row)| {
            let is_on_it = side
                .of(row?)
                .is_some_and(|cell| on_it.contains(&cell.number));
            is_on_it.then_some(first + line)
        });
        shown.last()
    };
    let row = last_on(Side::Old, place.old).max(last_on(Side::New, place.new))?;
    Some(UnderTheLine {
        row,
        side: match (diff.layout, place.new) {
            (Layout::Unified, _) => Side::Unified,
            (Layout::Split, Some(_)) => Side::New,
            (Layout::Split, None) => Side::Old,
        },
        gutter: diff.head.gutter,
    })
}

/// Whether `one` and `other` have a line of the same side.
pub(crate) fn meet(one: &Place, other: &Place) -> bool {
    let lines =
        |span: komrade_review_api::Span| -> Range<u32> { span.start..span.start + span.count };
    let meet = |one: Option<komrade_review_api::Span>, other: Option<komrade_review_api::Span>| {
        let (Some(one), Some(other)) = (one.map(lines), other.map(lines)) else {
            return false;
        };
        one.start < other.end && other.start < one.end
    };
    meet(one.old, other.old) || meet(one.new, other.new)
}
