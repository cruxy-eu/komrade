//! The state of the questions in one window.

use std::collections::{BTreeMap, BTreeSet};

use chrono::TimeDelta;
use komrade_control_api::{RunId, StreamMessage};
use komrade_hq_prose::WebPage;
use komrade_hq_shell::{
    AnswerStands, AnswerStep, Connection, Names, SessionName, Sight, StartedBy, Timestamp,
};
use komrade_kernel::QuestionId;
use komrade_kernel::{Address, SessionAddress, SessionId, WorkspaceAddress};
use komrade_questions_api::{self as api, Keeping, QuestionsChange, ReadLog, Terminals};
use komrade_questions_api::{PartGiven, QuestionText};
use komrade_sessions_api::{Place, SessionList, SessionListChange};

use crate::answers::{
    AnswerCommand, AnswerIs, AnswerOutcome, Answers, AnswersEvent, AnswersInput, Holds, Known,
    LookedUp, MyAnswer, MyAnswers, Stands, Was, is_the_same, is_under_way,
};
use crate::clock::is_over;
use crate::code::{
    CodeIs, CodeSaid, CodeShows, ReadCode, Sideways, lines_that_show, rest_of_the_code,
};
use crate::deleting::{Deleting, Deletion, DeletionAnswer, DeletionOutcome};
use crate::log::{Log, LogSaid};
use crate::motion::{COMES_IN, Motion, Moving, Side};
use crate::open::{OpenRows, Toward};
use crate::question::{
    AnsweredWhere, Asked, DecidedQuestion, Ended, ItemId, Kind, OpenQuestion, Question, Sent,
    Standing,
};
use crate::said::{self, QuestionsMessage};
use crate::wheel::{Distance, Does, Turn, Wheel};
use crate::words;
use crate::writing::{Saying, Writing};

/// How long the keys that answer rest at a question that came under them by itself, or changed.
pub const ANSWERS_REST_FOR: TimeDelta = TimeDelta::milliseconds(700);

/// How long the stream is cut off before a line over the questions says so. The line moves what is under it, and a daemon
/// that starts again is back before.
pub const CUT_OFF_IS_SAID_AFTER: TimeDelta = TimeDelta::seconds(2);

/// How long a question has to stand there before a number answers it, when nothing takes the answer back.
pub const FINAL_STANDS_FOR: TimeDelta = TimeDelta::seconds(1);

/// A message of the live stream of the sessions.
pub type SessionsMessage = StreamMessage<SessionList, SessionListChange>;

/// What reaches the questions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionsInput {
    /// The stream of the questions brought a message. Until the next one it is as that says, as far as anybody knows.
    Said(QuestionsMessage),
    /// These are all that are open now, with more around them than the daemon says yet.
    Open(Vec<OpenQuestion>),
    /// This came of reading the decision log.
    LogRead {
        read: ReadLog,
        said: LogSaid,
    },
    /// What came of a [`QuestionsEvent::LooksUp`].
    LookedUp {
        question: QuestionId,
        said: LookedUp,
    },
    /// What came of a [`QuestionsEvent::CodeAsked`].
    CodeRead {
        question: QuestionId,
        said: CodeSaid,
    },
    /// What came of a [`QuestionsEvent::Deletes`].
    CameOfDeleting {
        question: QuestionId,
        outcome: DeletionOutcome,
    },
    /// The stream of the sessions brought a message. They say where the one is that asks.
    Sessions(SessionsMessage),
    /// Nobody says what sessions there are.
    SessionsNotServed,
    /// Where the screen is now.
    Shown(Shown),
    /// Something I did, by a key or a click.
    Command(QuestionsCommand),
    /// The stream of the questions stands so now. While it is not live, what was open is so still, as far as anybody knows.
    Stands(Stands),
    /// What came of a [`QuestionsEvent::Answer`].
    Came {
        question: QuestionId,
        outcome: AnswerOutcome,
    },
    /// The wheel turned over the question in the Briefing.
    Turned(Turn),
    TimePassed,
}

/// Where the screen is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    /// The list, with the question that I am at next to it.
    List,
    /// That question alone, which fills the window.
    Briefing,
    /// I went from it to another place, and come back from there.
    BehindAnotherPlace,
    /// I am at a workspace.
    #[default]
    Away,
}

/// How the list is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Look {
    /// A table that fills the window. No key answers there: what I would answer is not in sight.
    #[default]
    Table,
    /// A narrow list, with the question that I am at next to it.
    WithTheQuestion,
}

/// Which questions are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    Open,
    Decided,
}

/// Something I did on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionsCommand {
    Next,
    Previous,
    /// Go to this question.
    GoTo(ItemId),
    Show(Filter),
    /// Show the question that I am at in the Briefing, or go back from there.
    ToggleBriefing,
    /// Show what is decided, or what is open again.
    ToggleDecided,
    /// Read more of what is decided.
    ShowOlder,
    /// Go back from the question to the table.
    ShowTable,
    /// Open the question that I am at in the table. At a question, answer with what I have, or else with what is
    /// recommended. When I am at no question, show the first of those that
    /// came, or go back when none did.
    GoOn,
    /// Take the answer with this number.
    Choose(usize),
    Say(Saying),
    /// Ask me again in an hour.
    Later,
    /// Give another answer in the place of the one that its agent has.
    Change,
    /// Leave that one as it is.
    LeaveChange,
    /// Delete the question that I am at, once I am asked whether I mean it.
    Delete,
    /// Go to the other answer of the two that I have then.
    OtherAnswer,
    /// I mean it.
    DeleteForGood,
    /// I do not.
    KeepIt,
    /// Have those back that I left for later.
    BringBackTheLater,
    /// Go to this part of the question, from 0.
    GoToPart(usize),
    /// Put the keys in the field.
    EnterField,
    LeaveField,
    /// This is in the field.
    Write(QuestionText),
    /// Answer with what is in the field.
    Submit,
    TakeBack(ItemId),
    /// Go back to the part of this question that I answered last.
    TakeBackAPart(QuestionId),
    /// Send what is held, though nobody knows whether its question waits.
    SendAllTheSame(ItemId),
    /// Go to the session that asks.
    GoToSession,
    /// Open a page that a text of an agent links to.
    OpenPage(WebPage),
    /// Show all of the code of the question that I am at, or its first lines again.
    ToggleCode,
    ScrollCode(Sideways),
}

impl QuestionsCommand {
    /// Whether I type with it, in a field.
    pub fn is_typing(&self) -> bool {
        match self {
            Self::Write(_) => true,
            Self::Next
            | Self::Previous
            | Self::GoTo(_)
            | Self::Show(_)
            | Self::ToggleBriefing
            | Self::ToggleDecided
            | Self::ShowOlder
            | Self::ShowTable
            | Self::GoOn
            | Self::Choose(_)
            | Self::Say(_)
            | Self::Later
            | Self::Change
            | Self::LeaveChange
            | Self::Delete
            | Self::OtherAnswer
            | Self::DeleteForGood
            | Self::KeepIt
            | Self::BringBackTheLater
            | Self::GoToPart(_)
            | Self::EnterField
            | Self::LeaveField
            | Self::Submit
            | Self::TakeBack(_)
            | Self::TakeBackAPart(_)
            | Self::SendAllTheSame(_)
            | Self::GoToSession
            | Self::OpenPage(_)
            | Self::ToggleCode
            | Self::ScrollCode(_) => false,
        }
    }
}

/// What the app has to do, or the rest of it may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionsEvent {
    /// This many are open now, which is another number than before.
    Waits(usize),
    /// I want to go to the session that asks, in its workspace.
    SessionAsked {
        workspace: WorkspaceAddress,
        session: SessionId,
    },
    /// I want to go to the session that asks, which is in no workspace and so has no tab.
    TerminalAsked(SessionName),
    /// I want to go to the session that asks, which is gone.
    SessionIsGone,
    /// I want to see this page in my browser.
    PageAsked(WebPage),
    /// I want to see the question that I am at in the Briefing.
    BriefingAsked,
    /// The code of the question that I am at scrolls by a step.
    CodeScrolled(Sideways),
    /// The question in the Briefing scrolls by so much.
    Scrolled(Distance),
    /// Ask the daemon to take this. What comes of it is taken in as [`QuestionsInput::Came`], always. The same answer may
    /// come again, and has to count once.
    Answer {
        question: QuestionId,
        given: Vec<PartGiven>,
        /// The moment of the answer that its agent was told, and that this one takes the place of.
        instead_of: Option<Timestamp>,
    },
    /// I wanted to take back an answer that left already.
    TooLate {
        question: QuestionId,
    },
    /// Read this of the decision log.
    LogAsked(ReadLog),
    /// Read the code of this question. What comes of it is taken in as [`QuestionsInput::CodeRead`], always.
    CodeAsked {
        question: QuestionId,
    },
    /// Delete this question for good. What comes of it is taken in as [`QuestionsInput::CameOfDeleting`], always.
    Deletes {
        question: QuestionId,
    },
    /// I deleted it, and the archive may still have it: say this. Nothing here shows it any more.
    MayBeInTheArchive {
        question: QuestionId,
        reason: String,
    },
    /// Ask the daemon whether this question is over. What comes of it is taken in as [`QuestionsInput::LookedUp`], always.
    LooksUp {
        question: QuestionId,
    },
    /// Ask the daemon anew what waits. What it says is taken in as [`QuestionsInput::Said`].
    AsksWhatWaits,
    FieldEntered,
    FieldLeft,
    /// An answer of mine was not sent: say this.
    NotAnswered {
        question: QuestionId,
        reason: String,
        /// Which one of those it is, from 1. What I said may be nowhere else, so nothing takes the place of it.
        nth: u64,
    },
    /// What [`QuestionsEvent::NotAnswered`] said of the answer `nth` is over: its question was deleted.
    NotAnsweredIsOver {
        question: QuestionId,
        nth: u64,
    },
    /// My answer had not left when its question was deleted: say that it is not sent, without what I said.
    WentWithItsQuestion {
        question: QuestionId,
    },
    /// My answer to it went to the session at `address`, in which no agent runs that would read it: say this.
    NobodyReads {
        question: QuestionId,
        address: Option<SessionAddress>,
    },
    /// I am done here, and want to go back to where I came from.
    Done,
}

/// The questions, as the window shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionsView {
    /// How many wait for me, as the daemon counts them, less those that I answered here since.
    pub waits: usize,
    pub filter: Filter,
    pub look: Look,
    /// The rows of the list, from top to bottom.
    pub rows: Vec<RowView>,
    pub selected: Option<ItemId>,
    /// Whether the code of that question is there.
    pub code_is: CodeIs,
    /// The same of the question that leaves the Briefing now.
    pub code_that_leaves: CodeIs,
    /// How many came while I was at none, because none was open.
    pub came: usize,
    /// How many are for later, and how many of those have no row.
    pub later: usize,
    pub for_later: usize,
    /// Whether I am where they can be had back: at their line, or at none because nothing else is open.
    pub is_at_later: bool,
    /// Whether it is known of every agent if it waits.
    pub terminals: Terminals,
    /// Why nobody can say that nothing is open.
    pub not_known: Option<NotKnown>,
    pub cut_off: CutOff,
    pub kept: Kept,
    /// Whether more is decided than the rows say, while they are of what is decided.
    pub has_older: bool,
    /// Why the decision log could not be read, the last time.
    pub not_read: Option<String>,
    /// Why what I decide now is not kept.
    pub not_kept: Option<String>,
    /// How many of this list the daemon has and cannot read.
    pub unreadable: usize,
    pub names: Names,
    /// How the question in the Briefing moves.
    pub motion: Motion,
    /// What I have for the question that I am at, and `writing_is` says what that is.
    pub writing: Option<Writing>,
    pub writing_is: WritingIs,
    pub field: Field,
    /// The question whose answer `⌘Z` takes back.
    pub answered_last: Option<ItemId>,
    /// What did not leave yet, and has no row that says so where I am.
    pub leaves: Option<Leaves>,
}

/// What it is that I have for the question that I am at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WritingIs {
    /// An answer that I can give.
    #[default]
    MyAnswer,
    /// What I typed and did not send before the question ended. Nothing sends it any more.
    NotSent,
}

/// An answer of mine that did not leave yet, for whoever does not see its question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaves {
    pub question: Question,
    pub mine: MyAnswer,
    /// How many more of them there are, all given before it.
    pub others: usize,
}

impl Default for QuestionsView {
    fn default() -> Self {
        Self {
            waits: 0,
            filter: Filter::Open,
            look: Look::Table,
            rows: Vec::new(),
            selected: None,
            code_is: CodeIs::default(),
            code_that_leaves: CodeIs::default(),
            came: 0,
            later: 0,
            for_later: 0,
            is_at_later: false,
            terminals: Terminals::Known,
            not_known: Some(NotKnown::NotSaidYet),
            cut_off: CutOff::Lasts,
            kept: Kept::NotSaidYet,
            has_older: false,
            not_read: None,
            not_kept: None,
            unreadable: 0,
            names: Names::default(),
            motion: Motion::Still,
            writing: None,
            writing_is: WritingIs::default(),
            field: Field::HasNot,
            answered_last: None,
            leaves: None,
        }
    }
}

/// For how long the stream of the questions is cut off, when it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CutOff {
    /// It may be back in a moment. A line would say so from `said_at` on.
    JustNow { said_at: Timestamp },
    #[default]
    Lasts,
}

/// Whether the keys are in the field of the question.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Field {
    HasTheKeys,
    #[default]
    HasNot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotKnown {
    NotSaidYet,
    /// The daemon does not serve them.
    NotServed,
    /// The stream ended, and is being opened. What was open is so still, as far as anybody knows.
    Connecting {
        as_of: Option<Timestamp>,
    },
    /// No daemon answers, or none did yet when there is no `as_of`.
    NoDaemon {
        as_of: Option<Timestamp>,
    },
    /// The daemon says more of them at once than the app takes.
    TooLarge {
        as_of: Option<Timestamp>,
    },
}

/// Whether anybody keeps what is decided.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kept {
    #[default]
    NotSaidYet,
    /// The daemon keeps none.
    NotYet,
    Kept,
}

/// One question on the list, with all that a row of any form says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub question: Question,
    pub is: RowIs,
    /// What I answered in this window.
    pub mine: Option<MyAnswer>,
    /// Why it waits no more, for one that left.
    pub ended: Option<&'static str>,
    /// The group that it is listed in. What is decided has none.
    pub section: Option<Section>,
    pub another: Another,
    pub deletion: Deletion,
    pub code_shows: CodeShows,
}

/// Whether I can give another answer to a question that is over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Another {
    #[default]
    NotOffered,
    Offered,
    /// I am giving it.
    IsWritten,
}

/// The groups of what is open, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    HoldsSomethingUp,
    StandsStill,
    CanWait,
    /// It came while I was there, and no row moves then.
    CameSince,
}

impl Section {
    pub(crate) fn of(open: &OpenQuestion) -> Self {
        match (&open.question.facts.holds_up, open.standing) {
            (Some(_), _) => Self::HoldsSomethingUp,
            (None, Standing::StandsStill { .. }) => Self::StandsStill,
            (None, Standing::WorksOn | Standing::NotKnown) => Self::CanWait,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowIs {
    Open {
        standing: Standing,
        answered: AnsweredWhere,
        /// What I answered, when its agent does not have it yet.
        sent: Option<Sent>,
        waits_for_me: bool,
    },
    /// It ended while I was there.
    Left,
    Decided(Ended),
}

impl From<&OpenQuestion> for RowView {
    fn from(open: &OpenQuestion) -> Self {
        Self {
            question: open.question.clone(),
            is: RowIs::Open {
                standing: open.standing,
                answered: open.answered_where(),
                sent: open.sent.clone(),
                waits_for_me: open.waits_for_me,
            },
            mine: None,
            ended: None,
            section: Some(Section::of(open)),
            another: Another::NotOffered,
            deletion: Deletion::NotOffered,
            code_shows: CodeShows::default(),
        }
    }
}

impl RowView {
    /// Whether it waits for my answer.
    pub fn is_open(&self) -> bool {
        match &self.is {
            RowIs::Open {
                sent, waits_for_me, ..
            } => {
                // Nobody took what I answered, and it asks in its terminal again.
                let is_back = |it: &MyAnswer| it.is == AnswerIs::Sent && sent.is_some();
                *waits_for_me && self.mine.as_ref().is_none_or(is_back)
            }
            RowIs::Left | RowIs::Decided(_) => false,
        }
    }

    /// How many lines show of each piece of its code, which `is` there or not.
    pub fn lines_that_show(&self, is: &CodeIs) -> Vec<usize> {
        lines_that_show(&self.question.code, is, self.code_shows)
    }

    /// Whether I can answer it here.
    pub fn takes_an_answer(&self) -> bool {
        match self.is {
            RowIs::Open { answered, .. } => self.is_open() && answered == AnsweredWhere::Here,
            RowIs::Decided(_) => self.another == Another::IsWritten,
            RowIs::Left => false,
        }
    }
}

/// What was said to be open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Said {
    #[default]
    NotYet,
    Open(Vec<OpenQuestion>),
}

/// Whether a daemon whose stream stands so serves the questions, as far as anybody knows.
fn serves(connection: Connection) -> bool {
    match connection {
        Connection::Live | Connection::Connecting | Connection::NoDaemon | Connection::TooLarge => {
            true
        }
        Connection::NotServed | Connection::NotKnown => false,
    }
}

/// How the rows of what is open are made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listing {
    Anew,
    GoesOn,
}

/// What [`QuestionsView`] says of the questions that are listed, by the [`Filter`].
struct Listed {
    rows: Vec<RowView>,
    selected: Option<ItemId>,
    came: usize,
    for_later: usize,
    is_at_later: bool,
    has_older: bool,
    not_read: Option<String>,
    unreadable: usize,
}

impl QuestionsView {
    /// Which row I am at, from 0, or nothing in the silence.
    pub fn place_of_the_selected(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.rows.iter().position(|it| it.question.id == *selected)
    }

    /// Why the silence cannot be said where it would stand, with no question that I am at. What came since and what is for
    /// later stand there all the same.
    pub fn instead_of_the_silence(&self) -> Option<NotKnown> {
        let is_silent = self.filter == Filter::Open
            && self.selected.is_none()
            && self.came == 0
            && !self.is_at_later;
        self.not_known.filter(|_| is_silent)
    }

    /// Why what is shown may have changed since, for a line over it. Where the silence would stand, that says it.
    pub fn may_be_old(&self) -> Option<NotKnown> {
        let why = self.not_known?;
        if matches!(self.cut_off, CutOff::JustNow { .. }) {
            return None;
        }
        match why {
            NotKnown::Connecting { .. } | NotKnown::NoDaemon { .. } | NotKnown::TooLarge { .. } => {
                self.instead_of_the_silence().is_none().then_some(why)
            }
            NotKnown::NotSaidYet | NotKnown::NotServed => None,
        }
    }
}

/// Where the Briefing begins when it comes to the front.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Begins {
    #[default]
    AtTheFirst,
    /// I asked for the question that I am at.
    WhereIAm,
}

/// The question that I give another answer to, and the one that its agent has.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Changing {
    question: QuestionId,
    instead_of: Sent,
    /// What its agent has already, so that the same again is nothing new.
    told: Option<Vec<PartGiven>>,
}

/// The state of the questions in one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestionsState {
    said: Said,
    /// What the daemon says, once its stream is open.
    followed: Option<api::OpenQuestions>,
    open: OpenRows,
    log: Log,
    code: ReadCode,
    deleting: Deleting,
    /// The questions of which I opened all of the code.
    whole_code: BTreeSet<QuestionId>,
    sessions: Option<SessionList>,
    shown: Shown,
    briefing_begins: Begins,
    moving: Moving,
    wheel: Wheel,
    filter: Filter,
    look: Look,
    /// What I did that `⌘Z` takes back, the last one at the end.
    parts: Vec<AnsweredPart>,
    answers: Answers,
    mine: MyAnswers,
    /// The questions that I answered and that did not get it yet, which nobody may tell of any more.
    answered: BTreeMap<QuestionId, Question>,
    /// How many of my answers were not sent.
    not_sent: u64,
    /// Which ones of those were said of each question.
    said_not_sent: BTreeMap<QuestionId, Vec<u64>>,
    /// The daemon that the stream is from.
    run: Option<RunId>,
    /// What I have for each question that I did not answer. It is there for as long as the window.
    writing: BTreeMap<QuestionId, Writing>,
    /// What I had typed for a question that ended, when I began to change its answer. It is there again when nothing
    /// comes of that.
    before_the_change: BTreeMap<QuestionId, Writing>,
    changing: Option<Changing>,
    field: Field,
    /// Until when no key answers, because the question came or changed under me.
    rests_until: Option<Timestamp>,
    cut_off: CutOff,
    /// Since when I am at the question that I am at.
    stands_since: Option<Timestamp>,
    /// How many were last said to be open.
    waited: usize,
    view: QuestionsView,
}

impl QuestionsState {
    pub fn view(&self) -> &QuestionsView {
        &self.view
    }

    pub(crate) fn shown(&self) -> Shown {
        self.shown
    }

    /// Whether the question that I am at is there with its answers.
    pub(crate) fn shows_the_question(&self) -> bool {
        match self.shown {
            Shown::Briefing => true,
            Shown::List => match self.look {
                Look::WithTheQuestion => true,
                Look::Table => false,
            },
            Shown::BehindAnotherPlace | Shown::Away => false,
        }
    }

    /// The question that I am at.
    pub fn selected(&self) -> Option<&RowView> {
        let selected = self.view.selected.as_ref()?;
        self.view.rows.iter().find(|it| it.question.id == *selected)
    }

    /// When it has to be told that time passed, if it has to.
    pub fn wakes_at(&self) -> Option<Timestamp> {
        let line = match self.cut_off {
            CutOff::JustNow { said_at } => Some(said_at),
            CutOff::Lasts => None,
        };
        let moves = self.moving.wakes_at().into_iter().chain(line);
        moves.chain(self.answers.wakes_at()).min()
    }

    /// Whether another question is coming into the Briefing. A key that I hold brings no further one before.
    pub fn is_coming(&self, now: Timestamp) -> bool {
        self.moving.is_coming(now)
    }

    pub fn handle(&mut self, input: QuestionsInput, now: Timestamp) -> Vec<QuestionsEvent> {
        let mut events = Vec::new();
        self.moving.time_passed(now);
        let (was_at, was_place) = (self.open.selected().cloned(), self.open.place());
        let (was_shown, was_field) = (self.shown, self.field);
        let (was_filter, was_look) = (self.filter, self.look);
        let was_read = self.is_read();
        let code_was = self.view.code_is.clone();
        let had_a_line_over_it = self.view.may_be_old().is_some();
        let has_ended = matches!(&input, QuestionsInput::Said(message) if ends_something(message));
        let had_decided = !self.log.rows().is_empty();
        let was_at_decided = match self.filter {
            Filter::Decided => self.log.selected().cloned(),
            Filter::Open => None,
        };
        // Only what the daemon says changes a question under me.
        let was_asked = match input {
            QuestionsInput::Open(_) | QuestionsInput::Said(_) => Some(self.asks_me()),
            _ => None,
        };
        // Nothing is over because nobody says any more what is open.
        let mut list = match (self.shown, &self.said) {
            (Shown::Away, _) | (_, Said::NotYet) => Listing::Anew,
            (Shown::List | Shown::Briefing | Shown::BehindAnotherPlace, Said::Open(_)) => {
                Listing::GoesOn
            }
        };
        match input {
            QuestionsInput::Said(message) => {
                events.extend(self.nobody_reads(&message));
                let deleted = deletes(&message).cloned();
                self.follow(message);
                if let Some(question) = deleted {
                    events.extend(self.lets_go(&question, now));
                }
                events.extend(self.hears_what_waits(now));
            }
            QuestionsInput::Open(open) => {
                self.said = Said::Open(open);
                events.extend(self.hears_what_waits(now));
            }
            QuestionsInput::Stands(stands) => {
                if !serves(stands.connection) {
                    self.said = Said::NotYet;
                    list = Listing::Anew;
                }
                events.extend(self.tells(AnswersInput::Stands(stands), now));
            }
            QuestionsInput::LogRead { read, mut said } => {
                if let LogSaid::Page(page) = &mut said {
                    let is_there = |id: &QuestionId| !self.deleting.has_deleted(id);
                    page.questions.retain(|it| is_there(&it.question.id));
                    page.unreadable.retain(|it| is_there(&it.id));
                }
                let next = self.log.said(&read, said);
                events.extend(next.map(QuestionsEvent::LogAsked));
            }
            QuestionsInput::LookedUp { question, said } => {
                events.extend(self.tells(AnswersInput::LookedUp { question, said }, now));
            }
            QuestionsInput::CodeRead { question, said } => {
                if !self.deleting.has_deleted(&question) {
                    self.code.said(question, said);
                }
            }
            QuestionsInput::CameOfDeleting { question, outcome } => {
                self.deleting.came(&question);
                let id = ItemId::Question(question.clone());
                let has_it = self.log.rows().iter().any(|it| it.question.id == id);
                match (outcome, has_it) {
                    (DeletionOutcome::Deleted, _) => events.extend(self.lets_go(&question, now)),
                    (DeletionOutcome::MayBeInTheArchive { reason }, _) => {
                        events.extend(self.lets_go(&question, now));
                        events.push(QuestionsEvent::MayBeInTheArchive { question, reason });
                    }
                    (DeletionOutcome::NotDeleted { reason }, true) => {
                        self.deleting.is_not_deleted(question, reason);
                    }
                    // It is off the list before the archive does it, and nobody knows whether that did.
                    (DeletionOutcome::NotDeleted { reason }, false) => {
                        events.push(QuestionsEvent::MayBeInTheArchive { question, reason });
                    }
                }
            }
            QuestionsInput::Sessions(message) => self.take_sessions(message),
            QuestionsInput::SessionsNotServed => self.sessions = None,
            QuestionsInput::Shown(shown) => {
                if shown == Shown::Away {
                    list = Listing::Anew;
                    self.open.leaves();
                    self.filter = Filter::Open;
                    self.look = Look::Table;
                    self.log.select_the_first();
                }
                self.comes_to(shown);
            }
            QuestionsInput::Command(command) => match self.command(command, now) {
                Some(Wants::Event(event)) => events.push(event),
                Some(Wants::Answer(AnswerCommand::BringBackTheLater)) => {
                    let first = self.open.rows().len();
                    let bring = AnswersInput::Command(AnswerCommand::BringBackTheLater);
                    events.extend(self.tells(bring, now));
                    self.renew(Listing::GoesOn);
                    let first = self.open.rows().get(first).map(|it| it.question.id.clone());
                    match first {
                        Some(first) => self.open.select(&first),
                        // Those that I left for later since I came in have their rows still.
                        None => self.open.go_to_the_next_open(),
                    }
                }
                Some(Wants::Answer(command)) => {
                    events.extend(self.tells(AnswersInput::Command(command), now));
                }
                None => {}
            },
            QuestionsInput::Came { question, outcome } => {
                let came = AnswersInput::Came { question, outcome };
                events.extend(self.tells(came, now));
            }
            QuestionsInput::Turned(turn) => events.extend(self.turned(turn, now)),
            QuestionsInput::TimePassed => {
                events.extend(self.tells(AnswersInput::TimePassed, now));
            }
        }
        // No key that I press for the question that I read is for the one that takes its place.
        let is_gone = |id: &ItemId| !self.log.rows().iter().any(|it| it.question.id == *id);
        if was_at_decided.as_ref().is_some_and(is_gone) {
            self.look = Look::Table;
        }
        // The part of the log that was read may be gone as a whole.
        let all_went = had_decided && self.log.rows().is_empty();
        if self.filter == Filter::Decided && (was_filter != self.filter || has_ended || all_went) {
            let last = self.log.read_the_last();
            events.extend(last.map(QuestionsEvent::LogAsked));
        }
        self.cut_off = self.cut_off_at(now);
        self.renew(list);
        events.extend(self.reads_the_code(was_read.as_ref()));
        match (was_shown, self.shown) {
            (Shown::Briefing, Shown::Briefing) if self.open.selected() != was_at.as_ref() => {
                let from = match self.open.place() > was_place {
                    true => Side::Below,
                    false => Side::Above,
                };
                self.moving.come(was_at.clone(), from, now);
            }
            (_, Shown::Briefing) => {}
            (_, Shown::List | Shown::BehindAnotherPlace | Shown::Away) => self.moving.stop(),
        }
        self.view.motion = self.moving.motion().clone();
        self.view.code_that_leaves = self.code_that_leaves();
        let was_in_sight = (was_shown, was_look, was_filter);
        self.settles_the_keys(was_asked, was_at.as_ref(), was_in_sight, now);
        // The line moves the answers under my mouse.
        if self.view.may_be_old().is_some() != had_a_line_over_it {
            self.rests_until = Some(now + ANSWERS_REST_FOR);
        }
        // So does code that turns out not to come.
        if self.view.code_is != code_was {
            self.rests_until = self.rests_until.max(Some(now + COMES_IN));
        }
        events.extend(match (was_field, self.field) {
            (Field::HasNot, Field::HasTheKeys) => Some(QuestionsEvent::FieldEntered),
            // Whoever brought another screen put the keys there.
            (Field::HasTheKeys, Field::HasNot) if self.shown == was_shown => {
                Some(QuestionsEvent::FieldLeft)
            }
            (Field::HasTheKeys | Field::HasNot, _) => None,
        });
        events.extend(self.says_how_many_wait());
        events
    }

    /// The question that I am at, as far as it asks me something.
    fn asks_me(&self) -> Option<(ItemId, Asked)> {
        let row = self.selected().filter(|it| it.is_open())?;
        Some((row.question.id.clone(), row.question.asked.clone()))
    }

    /// Says from when a key answers, and where the keys are, after something happened.
    fn settles_the_keys(
        &mut self,
        was_asked: Option<Option<(ItemId, Asked)>>,
        was_at: Option<&ItemId>,
        was_in_sight: (Shown, Look, Filter),
        now: Timestamp,
    ) {
        let in_sight = (self.shown, self.look, self.filter);
        let is_another = self.open.selected() != was_at || in_sight != was_in_sight;
        if was_asked.is_some_and(|before| before != self.asks_me()) {
            self.rests_until = Some(now + ANSWERS_REST_FOR);
        } else if is_another {
            // The key that brought it here may be pressed twice: it answered the one before, or opened the screen.
            self.rests_until = self.rests_until.max(Some(now + COMES_IN));
        }
        if is_another {
            self.stands_since = Some(now);
        }
        // What I type stays in the field until I leave it, whatever becomes of its question: the rest of a sentence would
        // be commands otherwise, and could go to a terminal.
        let is_typing = self.is_typing() && !is_another;
        if is_another {
            self.goes_to_what_was_not_sent();
        }
        let is_there = |it: &&RowView| {
            let not_sent = self.not_sent_to(it);
            it.takes_an_answer()
                || is_typing && self.filter == Filter::Open
                || not_sent.is_some_and(|it| is_typing || it.has_words())
        };
        let writing = self.selected().filter(|_| self.shows_the_question());
        let writing = writing.filter(is_there);
        let is = match writing.is_some_and(|it| !it.takes_an_answer()) {
            true => WritingIs::NotSent,
            false => WritingIs::MyAnswer,
        };
        let writing = writing.and_then(|it| self.writing_to(&it.question));
        if is_another || writing.is_none() {
            self.field = Field::HasNot;
        }
        self.view.field = self.field;
        self.view.writing = writing;
        self.view.writing_is = is;
    }

    /// What I have for the question of `row`, when that ended before I sent it.
    fn not_sent_to(&self, row: &RowView) -> Option<&Writing> {
        let is_over = match row.is {
            RowIs::Left | RowIs::Decided(_) => !row.takes_an_answer(),
            RowIs::Open { .. } => false,
        };
        let ItemId::Question(id) = &row.question.id else {
            return None;
        };
        let is_answered = self.mine.to(id).is_some_and(is_under_way);
        self.writing.get(id).filter(|_| is_over && !is_answered)
    }

    /// The question that I am at, when it ended before I sent what I typed.
    fn has_what_was_not_sent(&self) -> Option<&Question> {
        let row = self.selected().filter(|_| self.shows_the_question())?;
        let has_words = self.not_sent_to(row).is_some_and(Writing::has_words);
        has_words.then_some(&row.question)
    }

    /// No part of a question that ended is the next one to answer.
    fn goes_to_what_was_not_sent(&mut self) {
        let question = self.has_what_was_not_sent().map(|it| it.id.clone());
        if let Some(ItemId::Question(id)) = question
            && let Some(writing) = self.writing.get_mut(&id)
        {
            writing.goes_to_my_words();
        }
    }

    fn is_typing(&self) -> bool {
        self.field == Field::HasTheKeys
    }

    fn writing_to(&self, question: &Question) -> Option<Writing> {
        let ItemId::Question(id) = &question.id else {
            return None;
        };
        let began = self.writing.get(id);
        let began = began.map(|it| it.fits(question));
        Some(began.unwrap_or_else(|| Writing::to(question)))
    }

    /// The question `id`, also when it ended while I was away.
    fn question(&self, id: &QuestionId) -> Option<Question> {
        let mut rows = self.open.rows().iter();
        let is_it = |it: &ItemId| matches!(it, ItemId::Question(it) if it == id);
        let row = rows.find(|it| is_it(&it.question.id));
        let known = row.map(|it| it.question.clone()).or_else(|| {
            let over = self.followed.as_ref()?.over(id)?;
            Some(Question::from(&over.question))
        });
        known.or_else(|| self.answered.get(id).cloned())
    }

    fn follow(&mut self, message: QuestionsMessage) {
        for open in self.followed.iter().flat_map(|it| &it.questions) {
            if ends(&message, &open.question.id) {
                self.code.was_open(&open.question);
            }
        }
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                let before = self.run.replace(snapshot.run);
                if before.is_some_and(|it| it != snapshot.run) {
                    self.deleting.is_another_daemon();
                    self.log.is_another_daemon();
                }
                self.followed = Some(snapshot.state);
                self.log.was_not_told();
                self.code.tries_all_again();
            }
            StreamMessage::Change(change) => {
                if let Some(followed) = &mut self.followed {
                    followed.apply(change.change);
                }
            }
        }
        if let Some(followed) = &self.followed {
            self.said = Said::Open(said::open(followed));
            self.log.hears(&followed.over);
        }
    }

    /// Nothing here has the question `id` any more.
    fn lets_go(&mut self, id: &QuestionId, now: Timestamp) -> Vec<QuestionsEvent> {
        let gone = ItemId::Question(id.clone());
        // The daemon may say it only after it said that it is done.
        if let Some(followed) = &mut self.followed {
            followed.apply(QuestionsChange::QuestionDeleted { id: id.clone() });
        }
        self.deleting.is_gone(id);
        self.log.lets_go(id);
        self.open.lets_go(&gone);
        self.code.lets_go(id);
        self.whole_code.remove(id);
        self.changing.take_if(|it| it.question == *id);
        let question = id.clone();
        let mut events = self.tells(AnswersInput::Deleted { question }, now);
        let said = self.said_not_sent.remove(id).unwrap_or_default();
        events.extend(said.into_iter().map(|nth| {
            let question = id.clone();
            QuestionsEvent::NotAnsweredIsOver { question, nth }
        }));
        self.answered.remove(id);
        self.writing.remove(id);
        self.before_the_change.remove(id);
        self.parts.retain(|it| it.question != *id);
        events
    }

    /// The question that I am at, when I can delete it.
    pub(crate) fn can_be_deleted(&self) -> Option<&QuestionId> {
        let row = self.selected().filter(|_| self.shows_the_question())?;
        match (&row.deletion, &row.question.id) {
            (Deletion::Offered | Deletion::NotDeleted { .. }, ItemId::Question(id)) => Some(id),
            (Deletion::Offered | Deletion::NotDeleted { .. }, ItemId::Terminal { .. })
            | (Deletion::NotOffered | Deletion::IsAsked { .. } | Deletion::OnItsWay, _) => None,
        }
    }

    pub(crate) fn is_asked_to_delete(&self) -> bool {
        self.answer_to_deleting().is_some()
    }

    /// The answer that I am at, while I am asked whether to delete the question.
    fn answer_to_deleting(&self) -> Option<DeletionAnswer> {
        match self.selected()?.deletion {
            Deletion::IsAsked { at } => Some(at),
            Deletion::NotOffered
            | Deletion::Offered
            | Deletion::OnItsWay
            | Deletion::NotDeleted { .. } => None,
        }
    }

    /// That nobody reads my last answer, when `message` is the first that says so. What ended while nobody was heard is in
    /// the log alone.
    fn nobody_reads(&self, message: &QuestionsMessage) -> Option<QuestionsEvent> {
        let StreamMessage::Change(change) = message else {
            return None;
        };
        let QuestionsChange::QuestionLeft { over } = &change.change else {
            return None;
        };
        let id = &over.question.id;
        let known = self.followed.as_ref().and_then(|it| it.over(id));
        let is_said =
            known.is_some_and(|it| it.nobody_reads() && it.last_answer() == over.last_answer());
        (over.nobody_reads() && !is_said).then(|| QuestionsEvent::NobodyReads {
            question: id.clone(),
            address: over.question.asker.address.clone(),
        })
    }

    fn hears_what_waits(&mut self, now: Timestamp) -> Vec<QuestionsEvent> {
        let Said::Open(open) = &self.said else {
            return Vec::new();
        };
        let mut known = Known::default();
        for it in open {
            if let ItemId::Question(id) = &it.question.id {
                match &it.sent {
                    Some(sent) => {
                        known.answered.insert(id.clone(), sent.given.clone());
                    }
                    None => {
                        known.waits.insert(id.clone());
                    }
                }
            }
        }
        let over = self.followed.iter().flat_map(|it| &it.over);
        // One that is asked again under its ID is open, whatever became of it before.
        let over = over.filter(|it| !known.waits.contains(&it.question.id));
        known.last_at = over
            .clone()
            .filter_map(|it| Some((it.question.id.clone(), it.last_answer()?.at)))
            .collect();
        known.over = over
            .map(|it| {
                (
                    it.question.id.clone(),
                    it.counts().map(<[PartGiven]>::to_vec),
                )
            })
            .collect();
        self.tells(AnswersInput::Heard(known), now)
    }

    /// Has the answers take in `input`, and takes in what they say of it.
    fn tells(&mut self, input: AnswersInput, now: Timestamp) -> Vec<QuestionsEvent> {
        let said = self.answers.handle(input, now).into_iter();
        said.filter_map(|it| self.hears(it)).collect()
    }

    fn hears(&mut self, said: AnswersEvent) -> Option<QuestionsEvent> {
        match said {
            AnswersEvent::Changed(mine) => {
                let is_sent = |id: &QuestionId| {
                    let answer = mine.to(id);
                    answer.is_some_and(|it| it.is == AnswerIs::Sent)
                };
                // One that was sent before stays so, and what I wrote since is another answer.
                let was_sent = |id: &QuestionId| {
                    let answer = self.mine.to(id);
                    answer.is_some_and(|it| it.is == AnswerIs::Sent)
                };
                let stays = |id: &QuestionId| was_sent(id) || !is_sent(id);
                self.writing.retain(|id, _| stays(id));
                self.before_the_change.retain(|id, _| stays(id));
                self.parts.retain(|it| stays(&it.question));
                self.answered
                    .retain(|id, _| mine.to(id).is_some() && !is_sent(id));
                self.mine = mine;
                None
            }
            AnswersEvent::Answer {
                question,
                given,
                instead_of,
            } => Some(QuestionsEvent::Answer {
                question,
                given,
                instead_of,
            }),
            AnswersEvent::LooksUp { question } => Some(QuestionsEvent::LooksUp { question }),
            AnswersEvent::AsksWhatWaits => Some(QuestionsEvent::AsksWhatWaits),
            AnswersEvent::NotSent {
                question,
                reason,
                another,
            } => {
                self.can_be_written_again(&question);
                // Its session may be gone, and "Change" with it, so what I said is nowhere else.
                let reason = match another {
                    Some(given) => {
                        words::not_changed(self.question(&question).as_ref(), &given, &reason)
                    }
                    None => reason,
                };
                Some(self.not_answered(question, reason))
            }
            AnswersEvent::Dropped {
                question,
                given,
                counts,
            } => {
                self.forgets_the_change(&question);
                let known = self.question(&question);
                let reason = words::dropped(known.as_ref(), &given, counts.as_deref());
                Some(self.not_answered(question, reason))
            }
            AnswersEvent::WentWithItsQuestion { question } => {
                Some(QuestionsEvent::WentWithItsQuestion { question })
            }
            AnswersEvent::TookBack {
                question,
                was: Was::AnotherAnswer,
            } => {
                self.can_be_written_again(&question);
                if self.shown == Shown::List {
                    self.filter = Filter::Decided;
                    self.log.select(ItemId::Question(question.clone()));
                    self.begins_to_change(&question);
                }
                None
            }
            AnswersEvent::TookBack {
                question,
                was: Was::TheAnswer,
            } => {
                self.can_be_written_again(&question);
                self.filter = Filter::Open;
                // One that was for later has no row until now.
                self.renew(Listing::GoesOn);
                self.open.select(&ItemId::Question(question));
                None
            }
            AnswersEvent::TooLate { question } => Some(QuestionsEvent::TooLate { question }),
        }
    }

    fn not_answered(&mut self, question: QuestionId, reason: String) -> QuestionsEvent {
        self.not_sent += 1;
        let said = self.said_not_sent.entry(question.clone()).or_default();
        said.push(self.not_sent);
        QuestionsEvent::NotAnswered {
            question,
            reason,
            nth: self.not_sent,
        }
    }

    fn can_be_written_again(&mut self, question: &QuestionId) {
        if let Some(writing) = self.writing.get_mut(question) {
            writing.is_back();
        }
    }

    fn begins_to_change(&mut self, question: &QuestionId) {
        let mut rows = self.log.rows().iter();
        let row = rows.find(|it| it.question.id == ItemId::Question(question.clone()));
        let ended = row.and_then(|it| match &it.is {
            RowIs::Decided(ended) => Some(ended),
            RowIs::Open { .. } | RowIs::Left => None,
        });
        self.changing = ended.and_then(|ended| {
            let last = ended.last_answer.as_ref()?;
            Some(Changing {
                question: question.clone(),
                instead_of: last.clone(),
                told: ended.is_told_the_last().then(|| last.given.clone()),
            })
        });
    }

    /// Whether I can give another answer to the question of `row`: its agent has one of mine, which can be undone, and its
    /// session is there to be told.
    fn another(&self, row: &RowView) -> Another {
        let (ItemId::Question(id), RowIs::Decided(ended)) = (&row.question.id, &row.is) else {
            return Another::NotOffered;
        };
        if self.changing.as_ref().is_some_and(|it| it.question == *id) {
            return Another::IsWritten;
        }
        match self.deleting.stands(id) {
            Deletion::OnItsWay => return Another::NotOffered,
            Deletion::NotOffered
            | Deletion::Offered
            | Deletion::IsAsked { .. }
            | Deletion::NotDeleted { .. } => {}
        }
        let mut sessions = self.sessions.iter().flat_map(|it| &it.sessions);
        let session = sessions.find(|it| it.id == row.question.asker.session);
        // One in no workspace has no address, so no mail reaches it.
        let has_mail = session.is_some_and(|it| matches!(it.place, Place::Workspace { .. }));
        let is_offered = has_mail
            && ended.last_answer.is_some()
            && row.question.kind() == Kind::Question
            && !self.mine.to(id).is_some_and(is_under_way);
        match is_offered {
            true => Another::Offered,
            false => Another::NotOffered,
        }
    }

    /// The rows of what is decided, with what I am changing.
    fn decided(&self) -> Vec<RowView> {
        let mut rows = self.log.rows().to_vec();
        for row in &mut rows {
            row.another = self.another(row);
            if let ItemId::Question(id) = &row.question.id {
                let mine = self.mine.to(id);
                let mine = mine.filter(|it| it.instead_of.is_some() && is_under_way(it));
                row.mine = mine.cloned();
                // What I am about to say instead would go with it.
                row.deletion = match (row.another, &row.mine) {
                    (Another::IsWritten, _) | (_, Some(_)) => Deletion::NotOffered,
                    (Another::NotOffered | Another::Offered, None) => self.deleting.stands(id),
                };
            }
        }
        rows
    }

    /// What I am changing, or am asked to delete, is what I am at, or I left it.
    fn leaves_what_is_out_of_sight(&mut self) {
        let at = match self.filter {
            Filter::Decided => self.log.selected().filter(|_| self.shows_the_question()),
            Filter::Open => None,
        };
        self.deleting.is_at(at);
        self.changing
            .take_if(|it| at != Some(&ItemId::Question(it.question.clone())));
    }

    fn keys_rest(&self, now: Timestamp) -> bool {
        // A clock that was set back holds no key for longer than it should.
        let rests = |until: Timestamp| now < until && until <= now + ANSWERS_REST_FOR;
        self.rests_until.is_some_and(rests)
    }

    /// The question that a key answers at `now`, if one does.
    fn takes_an_answer(&self, now: Timestamp) -> Option<&Question> {
        let rests = self.moving.is_coming(now) || self.keys_rest(now);
        let row = self.selected().filter(|it| it.takes_an_answer())?;
        (self.shows_the_question() && !rests).then_some(&row.question)
    }

    /// Whether I am at the question for long enough to take an answer that nothing takes back.
    fn has_stood(&self, question: &Question, now: Timestamp) -> bool {
        let since = self.stands_since.unwrap_or(now);
        question.kind().is_answered_at_once() || is_over(since, FINAL_STANDS_FOR, now)
    }

    /// Changes what I have for the question that I am at, and answers it once `with` says with what.
    fn answers(
        &mut self,
        now: Timestamp,
        with: impl FnOnce(&mut Writing, &Question) -> Option<Vec<PartGiven>>,
    ) -> Option<Wants> {
        let question = self.takes_an_answer(now)?.clone();
        let ItemId::Question(id) = question.id.clone() else {
            return None;
        };
        let mut writing = self.writing_to(&question)?;
        let part = writing.part;
        let given = with(&mut writing, &question);
        if given.is_none() && writing.part != part {
            let question = id.clone();
            self.parts.push(AnsweredPart { question, part });
        }
        self.writing.insert(id.clone(), writing);
        let given = given?;
        let changing = self.changing.take();
        if let Some(told) = changing.as_ref().and_then(|it| it.told.as_ref())
            && is_the_same(&given, told)
        {
            self.forgets_the_change(&id);
            return None;
        }
        self.answered.insert(id.clone(), question);
        if changing.is_none() {
            self.open.go_to_the_next_open();
        }
        Some(Wants::Answer(AnswerCommand::Give {
            question: id,
            given,
            instead_of: changing.map(|it| it.instead_of.at),
        }))
    }

    /// Nothing comes of what I wrote for the change, and what I had typed before it is there again.
    fn forgets_the_change(&mut self, id: &QuestionId) {
        match self.before_the_change.remove(id) {
            Some(before) => self.writing.insert(id.clone(), before),
            None => self.writing.remove(id),
        };
        self.parts.retain(|it| it.question != *id);
    }

    fn comes_to(&mut self, shown: Shown) {
        let begins = std::mem::take(&mut self.briefing_begins);
        match (self.shown, shown) {
            (Shown::Briefing, Shown::List) => {
                if !self.selected().is_some_and(RowView::is_open) {
                    self.open.go_to_the_next_open();
                }
            }
            (Shown::List | Shown::Away, Shown::Briefing) => {
                self.filter = Filter::Open;
                self.wheel = Wheel::default();
                match begins {
                    Begins::AtTheFirst => self.open.go_to_the_first(),
                    Begins::WhereIAm => {}
                }
            }
            // I come back to the question that I left there.
            (Shown::BehindAnotherPlace, Shown::Briefing) => {}
            (_, Shown::List | Shown::Briefing | Shown::BehindAnotherPlace | Shown::Away) => {}
        }
        if self.shown != shown {
            // I went elsewhere myself.
            self.field = Field::HasNot;
        }
        self.shown = shown;
    }

    fn turned(&mut self, turn: Turn, now: Timestamp) -> Option<QuestionsEvent> {
        if self.shown != Shown::Briefing {
            return None;
        }
        match self.wheel.turn(turn, now) {
            Does::Nothing => {}
            Does::Scrolls(by) => return Some(QuestionsEvent::Scrolled(by)),
            Does::Follows(by) => self.moving.follow(by, now),
            Does::Next => return self.go(Toward::Next, now),
            Does::Previous => return self.go(Toward::Previous, now),
        }
        None
    }

    fn command(&mut self, command: QuestionsCommand, now: Timestamp) -> Option<Wants> {
        match command {
            QuestionsCommand::Next => return self.go(Toward::Next, now).map(Wants::Event),
            QuestionsCommand::Previous => return self.go(Toward::Previous, now).map(Wants::Event),
            QuestionsCommand::ToggleBriefing => match (self.shown, self.filter) {
                (Shown::Briefing, _) => return Some(Wants::Event(QuestionsEvent::Done)),
                (Shown::List, Filter::Open) if self.open.selected().is_some() => {
                    self.briefing_begins = Begins::WhereIAm;
                    return Some(Wants::Event(QuestionsEvent::BriefingAsked));
                }
                (Shown::List | Shown::BehindAnotherPlace | Shown::Away, _) => {}
            },
            QuestionsCommand::GoTo(id) => {
                match self.filter {
                    Filter::Open => self.open.select(&id),
                    Filter::Decided => self.log.select(id),
                }
                self.look = Look::WithTheQuestion;
            }
            QuestionsCommand::ShowTable => self.look = Look::Table,
            QuestionsCommand::Show(filter) => self.filter = filter,
            QuestionsCommand::ShowOlder => {
                let older = self.log.read_older();
                return older.map(|it| Wants::Event(QuestionsEvent::LogAsked(it)));
            }
            QuestionsCommand::ToggleDecided => {
                self.filter = match self.filter {
                    Filter::Open => Filter::Decided,
                    Filter::Decided => Filter::Open,
                }
            }
            QuestionsCommand::GoOn => {
                let is_in_the_table = self.shown == Shown::List && self.look == Look::Table;
                if is_in_the_table && self.view.selected.is_some() {
                    self.look = Look::WithTheQuestion;
                    return None;
                }
                match self.answer_to_deleting() {
                    // The key that made HQ ask may be pressed twice.
                    Some(_) if self.keys_rest(now) => return None,
                    Some(DeletionAnswer::KeepIt) => {
                        self.deleting.leaves();
                        return None;
                    }
                    Some(DeletionAnswer::DeleteForGood) => {
                        return self.deletes(now).map(Wants::Event);
                    }
                    None => {}
                }
                match self.filter {
                    Filter::Open if self.open.is_at_later() => {
                        return Some(Wants::Answer(AnswerCommand::BringBackTheLater));
                    }
                    Filter::Open if self.open.selected().is_none() => {
                        if self.view.came > 0 {
                            self.open.go_to_the_first();
                            if self.shown == Shown::List {
                                self.look = Look::WithTheQuestion;
                            }
                            return None;
                        }
                        if self.view.not_known.is_none() {
                            return Some(Wants::Event(QuestionsEvent::Done));
                        }
                    }
                    Filter::Open | Filter::Decided => {}
                }
                return self.answers(now, |it, question| it.go_on(question));
            }
            QuestionsCommand::Choose(number) => {
                let question = self.takes_an_answer(now)?;
                if self.has_stood(question, now) {
                    return self.answers(now, |it, question| it.choose(question, number));
                }
            }
            QuestionsCommand::Say(saying) => {
                return self.answers(now, |it, question| it.say(question, saying));
            }
            QuestionsCommand::Submit => {
                return self.answers(now, |it, question| it.submit(question));
            }
            QuestionsCommand::GoToPart(part) => {
                let question = self.takes_an_answer(now);
                let question = question.or_else(|| self.has_what_was_not_sent())?.clone();
                let mut writing = self.writing_to(&question)?;
                if let ItemId::Question(id) = question.id {
                    writing.go_to(part);
                    self.writing.insert(id, writing);
                }
            }
            QuestionsCommand::Change => {
                let row = self.selected().filter(|_| self.shows_the_question())?;
                if row.another == Another::Offered
                    && let ItemId::Question(id) = row.question.id.clone()
                {
                    let before = self.writing.get(&id).filter(|it| it.has_words()).cloned();
                    // With an empty field, what I had typed before an earlier change is still what comes back.
                    if let Some(before) = before {
                        self.before_the_change.insert(id.clone(), before);
                    }
                    self.deleting.leaves();
                    self.begins_to_change(&id);
                }
            }
            QuestionsCommand::Delete => {
                if self.keys_rest(now) {
                    return None;
                }
                let question = self.can_be_deleted()?.clone();
                self.deleting.asks(question);
                self.rests_until = Some(now + ANSWERS_REST_FOR);
            }
            QuestionsCommand::OtherAnswer => self.deleting.goes_to_the_other_answer(),
            QuestionsCommand::DeleteForGood => return self.deletes(now).map(Wants::Event),
            QuestionsCommand::KeepIt => self.deleting.leaves(),
            QuestionsCommand::LeaveChange => {
                let changing = self.changing.take()?;
                self.forgets_the_change(&changing.question);
            }
            // Its agent has an answer, so nothing waits for me until later.
            QuestionsCommand::Later if self.changing.is_some() => {}
            QuestionsCommand::Later => {
                let ItemId::Question(question) = self.takes_an_answer(now)?.id.clone() else {
                    return None;
                };
                self.open.go_to_the_next_open();
                let later = AnswerCommand::Later { question };
                return Some(Wants::Answer(later));
            }
            QuestionsCommand::BringBackTheLater => {
                return Some(Wants::Answer(AnswerCommand::BringBackTheLater));
            }
            // A click has put the keys there already, so this waits for no rest: only sending does.
            QuestionsCommand::EnterField => {
                let selected = self.selected().filter(|it| it.takes_an_answer());
                let selected = selected.filter(|_| self.shows_the_question());
                if selected.is_some() || self.has_what_was_not_sent().is_some() {
                    self.field = Field::HasTheKeys;
                }
            }
            QuestionsCommand::LeaveField => self.field = Field::HasNot,
            // What I type is mine, also while no key answers.
            QuestionsCommand::Write(words) => {
                let is_typing = self.is_typing();
                let row = self
                    .selected()
                    .filter(|it| it.takes_an_answer() || is_typing)?;
                let mut writing = self.writing_to(&row.question)?;
                if let ItemId::Question(id) = row.question.id.clone() {
                    writing.write(words);
                    self.writing.insert(id, writing);
                }
            }
            QuestionsCommand::TakeBackAPart(question) => self.takes_a_part_back(&question),
            QuestionsCommand::TakeBack(ItemId::Question(question)) => {
                return Some(Wants::Answer(AnswerCommand::TakeBack { question }));
            }
            QuestionsCommand::SendAllTheSame(ItemId::Question(question)) => {
                let send = AnswerCommand::SendAllTheSame { question };
                return Some(Wants::Answer(send));
            }
            QuestionsCommand::TakeBack(ItemId::Terminal { .. })
            | QuestionsCommand::SendAllTheSame(ItemId::Terminal { .. }) => {}
            QuestionsCommand::GoToSession => return self.goes_to_the_session().map(Wants::Event),
            QuestionsCommand::OpenPage(page) => {
                return Some(Wants::Event(QuestionsEvent::PageAsked(page)));
            }
            QuestionsCommand::ToggleCode => {
                let ItemId::Question(id) = self.has_more_code()?.question.id.clone() else {
                    return None;
                };
                if !self.whole_code.remove(&id) {
                    self.whole_code.insert(id);
                }
                // The answers are somewhere else now.
                self.rests_until = self.rests_until.max(Some(now + COMES_IN));
            }
            QuestionsCommand::ScrollCode(toward) => {
                self.has_code()?;
                return Some(Wants::Event(QuestionsEvent::CodeScrolled(toward)));
            }
        }
        None
    }

    fn deletes(&mut self, now: Timestamp) -> Option<QuestionsEvent> {
        if self.keys_rest(now) {
            return None;
        }
        let question = self.deleting.agrees()?;
        Some(QuestionsEvent::Deletes { question })
    }

    fn go(&mut self, toward: Toward, now: Timestamp) -> Option<QuestionsEvent> {
        match (self.shown, self.filter) {
            (Shown::Briefing, _) => {
                if !self.open.step(toward) {
                    let toward = match toward {
                        Toward::Next => Side::Below,
                        Toward::Previous => Side::Above,
                    };
                    self.moving.give(toward, now);
                }
                None
            }
            (Shown::List | Shown::BehindAnotherPlace | Shown::Away, Filter::Open) => {
                self.open.go(toward);
                None
            }
            (Shown::List | Shown::BehindAnotherPlace | Shown::Away, Filter::Decided) => {
                self.log.go(toward).map(QuestionsEvent::LogAsked)
            }
        }
    }

    fn goes_to_the_session(&self) -> Option<QuestionsEvent> {
        let id = &self.selected()?.question.asker.session;
        let mut sessions = self.sessions.iter().flat_map(|it| &it.sessions);
        let Some(session) = sessions.find(|it| it.id == *id) else {
            return Some(QuestionsEvent::SessionIsGone);
        };
        let id = session.id.clone();
        Some(match &session.place {
            Place::Workspace { workspace } => QuestionsEvent::SessionAsked {
                workspace: workspace.clone(),
                session: id,
            },
            Place::Home { .. } | Place::Free => QuestionsEvent::TerminalAsked(SessionName {
                id,
                name: session.name.clone(),
                started_by: StartedBy::Komrade,
            }),
        })
    }

    fn take_sessions(&mut self, message: SessionsMessage) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.sessions = Some(snapshot.state);
            }
            StreamMessage::Change(change) => {
                if let Some(sessions) = &mut self.sessions {
                    sessions.apply(change.change);
                }
            }
        }
    }

    fn cut_off_at(&self, now: Timestamp) -> CutOff {
        let stands = self.answers.stands();
        let since = stands.live_at.filter(|_| match stands.connection {
            Connection::Connecting | Connection::NoDaemon => true,
            Connection::Live
            | Connection::NotServed
            | Connection::NotKnown
            | Connection::TooLarge => false,
        });
        match since {
            // The clock may have been set back.
            Some(since) if (since..since + CUT_OFF_IS_SAID_AFTER).contains(&now) => {
                let said_at = since + CUT_OFF_IS_SAID_AFTER;
                CutOff::JustNow { said_at }
            }
            Some(_) | None => CutOff::Lasts,
        }
    }

    /// Why nobody can say that nothing is open.
    fn not_known(&self) -> Option<NotKnown> {
        let Stands {
            connection,
            live_at: as_of,
        } = self.answers.stands();
        match (connection, &self.said) {
            (Connection::NotServed | Connection::NotKnown, _) => Some(NotKnown::NotServed),
            (Connection::TooLarge, _) => Some(NotKnown::TooLarge { as_of }),
            (Connection::NoDaemon, _) => Some(NotKnown::NoDaemon { as_of }),
            (Connection::Live | Connection::Connecting, Said::NotYet) => Some(NotKnown::NotSaidYet),
            (Connection::Connecting, Said::Open(_)) => Some(NotKnown::Connecting { as_of }),
            (Connection::Live, Said::Open(_)) => None,
        }
    }

    fn renew(&mut self, list: Listing) {
        self.leaves_what_is_out_of_sight();
        let now: Option<&[_]> = match &self.said {
            Said::Open(open) => Some(open),
            Said::NotYet => None,
        };
        match (list, now) {
            // Nobody ended the question that I type an answer to.
            (_, None) if self.is_typing() => self.open.take(&self.mine),
            (Listing::Anew, _) if !self.is_typing() => {
                self.open.anew(now.unwrap_or_default(), &self.mine)
            }
            (Listing::Anew | Listing::GoesOn, _) => {
                self.open.go_on(now.unwrap_or_default(), &self.mine)
            }
        }
        let not_known = self.not_known();
        let waits = self.how_many_wait();
        let Listed {
            mut rows,
            selected,
            came,
            for_later,
            is_at_later,
            has_older,
            not_read,
            unreadable,
        } = match self.filter {
            Filter::Open => self.lists_what_is_open(),
            Filter::Decided => self.lists_what_is_decided(),
        };
        // The silence, and how many came since, stand in the place of the question.
        let is_over = selected.is_none() && !rows.is_empty() && !rows.iter().any(RowView::is_open);
        let look = match is_over {
            true => Look::WithTheQuestion,
            false => self.look,
        };
        for row in &mut rows {
            row.code_shows = match &row.question.id {
                ItemId::Question(id) if self.whole_code.contains(id) => CodeShows::All,
                ItemId::Question(_) | ItemId::Terminal { .. } => CodeShows::FirstLines,
            };
        }
        let here = rows
            .iter_mut()
            .find(|it| selected.as_ref() == Some(&it.question.id));
        let code_is = here.map_or(CodeIs::Here, |it| self.code.completes(&mut it.question));
        let addresses: Vec<_> = rows.iter().filter_map(address_of).collect();
        self.view = QuestionsView {
            waits,
            filter: self.filter,
            look,
            selected,
            code_is,
            code_that_leaves: CodeIs::Here,
            came,
            later: self.open.later(),
            for_later,
            is_at_later,
            terminals: match &self.followed {
                Some(followed) => followed.terminals,
                None => Terminals::Known,
            },
            not_known,
            cut_off: self.cut_off,
            kept: self.log.kept(),
            has_older,
            not_read,
            not_kept: match self.followed.as_ref().map(|it| &it.keeping) {
                Some(Keeping::NotKept { reason }) => Some(reason.clone()),
                Some(Keeping::Kept | Keeping::Unknown) | None => None,
            },
            unreadable,
            names: Names::new(&addresses, None),
            motion: Motion::Still,
            writing: None,
            writing_is: WritingIs::default(),
            field: Field::HasNot,
            answered_last: self.mine.last().cloned().map(ItemId::Question),
            leaves: self.leaves_unseen(&rows),
            rows,
        };
    }

    /// The question that I am at, when it is there with its code.
    pub(crate) fn has_code(&self) -> Option<&RowView> {
        let row = self.selected().filter(|_| self.shows_the_question())?;
        (!row.question.code.is_empty()).then_some(row)
    }

    /// The same, when not all of that code shows at first.
    pub(crate) fn has_more_code(&self) -> Option<&RowView> {
        let row = self.has_code()?;
        rest_of_the_code(&row.question.code, &self.view.code_is).map(|_| row)
    }

    /// The question that leaves shows its code to the end as I saw it.
    fn code_that_leaves(&mut self) -> CodeIs {
        let Motion::Comes {
            leaves: Some(leaves),
            ..
        } = &self.view.motion
        else {
            return CodeIs::Here;
        };
        let row = self
            .view
            .rows
            .iter_mut()
            .find(|it| it.question.id == *leaves);
        row.map_or(CodeIs::Here, |it| self.code.completes(&mut it.question))
    }

    /// The question that I see with its answers.
    fn is_read(&self) -> Option<ItemId> {
        let row = self.selected().filter(|_| self.shows_the_question())?;
        Some(row.question.id.clone())
    }

    /// Asks for the code of the question that I am at, when it is told without. What was not read before is tried again when
    /// I come to it.
    fn reads_the_code(&mut self, was_read: Option<&ItemId>) -> Option<QuestionsEvent> {
        let is_read = self.is_read();
        if let Some(id) = &is_read
            && is_read.as_ref() != was_read
        {
            self.code.tries_again(id);
            if let CodeIs::NotRead { .. } = self.view.code_is {
                self.view.code_is = CodeIs::NotAsked;
            }
        }
        match self.view.code_is {
            CodeIs::NotAsked => {}
            CodeIs::Here | CodeIs::OnTheWay | CodeIs::NotRead { .. } => return None,
        }
        let row = self.selected().filter(|_| self.shows_the_question())?;
        let question = row.question.clone();
        let question = self.code.is_at(&question)?;
        self.view.code_is = CodeIs::OnTheWay;
        Some(QuestionsEvent::CodeAsked { question })
    }

    fn lists_what_is_open(&self) -> Listed {
        let over = |id: &ItemId| match id {
            ItemId::Question(id) => self.followed.as_ref()?.over(id),
            ItemId::Terminal { .. } => None,
        };
        let mut rows = self.open.rows().to_vec();
        for row in rows.iter_mut().filter(|it| it.is == RowIs::Left) {
            row.ended = Some(words::left(over(&row.question.id)));
        }
        let is_at_later = self.open.is_at_later();
        let came = match self.open.selected() {
            None if !is_at_later => rows.iter().filter(|it| it.is_open()).count(),
            Some(_) | None => 0,
        };
        Listed {
            rows,
            selected: self.open.selected().cloned(),
            came,
            for_later: self.open.later_without_a_row(),
            is_at_later,
            has_older: false,
            not_read: None,
            unreadable: self.followed.as_ref().map_or(0, |it| it.unreadable.len()),
        }
    }

    fn lists_what_is_decided(&self) -> Listed {
        Listed {
            rows: self.decided(),
            selected: self.log.selected().cloned(),
            came: 0,
            for_later: 0,
            is_at_later: false,
            has_older: self.log.has_older(),
            not_read: self.log.not_read().map(str::to_owned),
            unreadable: self.log.unreadable(),
        }
    }

    /// The last answer that did not leave yet, unless one of `rows` tells me of it. It is the one that `⌘Z` takes back, so an
    /// older one waits until it is the last.
    fn leaves_unseen(&self, rows: &[RowView]) -> Option<Leaves> {
        let rows = match self.shown {
            Shown::List | Shown::Briefing => rows,
            Shown::BehindAnotherPlace | Shown::Away => &[],
        };
        let is_seen = |id: &QuestionId| {
            let mut rows = rows.iter();
            rows.any(|it| it.mine.is_some() && it.question.id == ItemId::Question(id.clone()))
        };
        let (last, older) = self.mine.held().split_last()?;
        if is_seen(last) {
            return None;
        }
        Some(Leaves {
            question: self.answered.get(last)?.clone(),
            mine: self.mine.to(last)?.clone(),
            others: older.iter().filter(|it| !is_seen(it)).count(),
        })
    }

    fn how_many_wait(&self) -> usize {
        let Said::Open(open) = &self.said else {
            return 0;
        };
        let open = open.iter().filter(|it| it.waits_for_me);
        let answered_here = open.clone().filter(|it| self.is_answered_here(it)).count();
        let all = match &self.followed {
            Some(followed) => followed.waiting().total(),
            None => open.count(),
        };
        all.saturating_sub(answered_here)
    }

    /// Whether I answered it in this window, and the daemon does not say so yet. One for later waits as before, and so does
    /// one of which only I can say whether its answer leaves.
    fn is_answered_here(&self, open: &OpenQuestion) -> bool {
        let ItemId::Question(id) = &open.question.id else {
            return false;
        };
        self.mine.to(id).is_some_and(|it| match &it.is {
            AnswerIs::Held(Holds::NotKnown) | AnswerIs::Later { .. } | AnswerIs::Dropped => false,
            AnswerIs::Held(Holds::Until(_) | Holds::NotHeard)
            | AnswerIs::OnItsWay
            | AnswerIs::MayBeSent { .. } => true,
            AnswerIs::Sent => open.sent.is_none(),
        })
    }

    /// What its agent has, while I give another answer.
    pub(crate) fn is_changing(&self) -> bool {
        self.changing.is_some()
    }

    /// Goes back to the part of `question` that I answered last.
    fn takes_a_part_back(&mut self, question: &QuestionId) {
        let last = self.parts.iter().rposition(|it| it.question == *question);
        let Some(last) = last.filter(|_| self.takes_a_part(question)) else {
            return;
        };
        let AnsweredPart { part, .. } = self.parts.remove(last);
        if let Some(writing) = self.writing.get_mut(question) {
            writing.takes_back(part);
        }
        if !self.is_being_changed(question) {
            self.filter = Filter::Open;
            self.open.select(&ItemId::Question(question.clone()));
        }
    }

    fn is_being_changed(&self, question: &QuestionId) -> bool {
        let changing = self.changing.as_ref();
        changing.is_some_and(|it| it.question == *question)
    }

    /// Whether I can answer a part of `question` anew now.
    fn takes_a_part(&self, question: &QuestionId) -> bool {
        let mut rows = self.open.rows().iter();
        self.is_being_changed(question)
            || rows.any(|it| {
                it.question.id == ItemId::Question(question.clone()) && it.takes_an_answer()
            })
    }

    /// What `⌘Z` is about of all that I answered: the parts of questions, and then the answers, the last one that I gave of
    /// each at the end.
    pub fn answers_to_take_back(&self) -> Vec<AnswerStep> {
        let mut steps: Vec<AnswerStep> = Vec::new();
        for AnsweredPart { question, .. } in &self.parts {
            let nth = steps.iter().filter(|it| it.question == *question).count();
            let sight = match self.takes_a_part(question) {
                true => self.sight_of_the_parts(),
                false => Sight::Away,
            };
            steps.push(AnswerStep {
                question: question.clone(),
                stands: AnswerStands::Part { nth, sight },
            });
        }
        let in_the_line = self.view.leaves.as_ref().map(|it| &it.question.id);
        steps.extend(self.answers.to_take_back().into_iter().map(|mut step| {
            let id = ItemId::Question(step.question.clone());
            if step.stands == AnswerStands::Held && in_the_line == Some(&id) {
                step.stands = AnswerStands::HeldInTheLine;
            }
            step
        }));
        steps
    }

    /// Whether I see the question of a part that I would go back to.
    fn sight_of_the_parts(&self) -> Sight {
        match self.shown {
            _ if self.shows_the_question() => Sight::Here,
            Shown::List | Shown::Briefing => Sight::AtTheOthers,
            Shown::BehindAnotherPlace | Shown::Away => Sight::Away,
        }
    }

    fn says_how_many_wait(&mut self) -> Option<QuestionsEvent> {
        let waits = self.view.waits;
        let before = std::mem::replace(&mut self.waited, waits);
        (before != waits).then_some(QuestionsEvent::Waits(waits))
    }
}

/// Whether that message can say that a question is over, or more of how it ended.
fn ends_something(message: &QuestionsMessage) -> bool {
    match message {
        StreamMessage::Snapshot(_) | StreamMessage::Resync(_) => true,
        StreamMessage::Change(change) => {
            matches!(change.change, QuestionsChange::QuestionLeft { .. })
        }
    }
}

/// The question that `message` says I deleted.
fn deletes(message: &QuestionsMessage) -> Option<&QuestionId> {
    let StreamMessage::Change(change) = message else {
        return None;
    };
    match &change.change {
        QuestionsChange::QuestionDeleted { id } => Some(id),
        QuestionsChange::QuestionChanged { .. }
        | QuestionsChange::QuestionLeft { .. }
        | QuestionsChange::InTerminalsChanged { .. }
        | QuestionsChange::KeepingChanged { .. }
        | QuestionsChange::Unknown => None,
    }
}

/// Whether the question `id`, which was open, is so no more once `message` came.
fn ends(message: &QuestionsMessage, id: &QuestionId) -> bool {
    match message {
        StreamMessage::Snapshot(now) | StreamMessage::Resync(now) => {
            now.state.questions.iter().all(|it| it.question.id != *id)
        }
        StreamMessage::Change(change) => match &change.change {
            QuestionsChange::QuestionLeft { over } => over.question.id == *id,
            QuestionsChange::QuestionChanged { .. }
            | QuestionsChange::QuestionDeleted { .. }
            | QuestionsChange::InTerminalsChanged { .. }
            | QuestionsChange::KeepingChanged { .. }
            | QuestionsChange::Unknown => false,
        },
    }
}

impl From<DecidedQuestion> for RowView {
    fn from(decided: DecidedQuestion) -> Self {
        Self {
            question: decided.question,
            is: RowIs::Decided(decided.ended),
            mine: None,
            ended: None,
            section: None,
            another: Another::NotOffered,
            deletion: Deletion::NotOffered,
            code_shows: CodeShows::default(),
        }
    }
}

/// A part of a question that I answered, before I went on to another one of it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AnsweredPart {
    question: QuestionId,
    part: usize,
}

/// What comes of something I did.
enum Wants {
    Event(QuestionsEvent),
    Answer(AnswerCommand),
}

/// The address of whoever asks, as the names know it.
pub(crate) fn address_of(row: &RowView) -> Option<Address> {
    let address = row.question.asker.address.as_ref()?;
    Some(Address::Session {
        session: address.session.clone(),
        workspace: address.workspace.clone(),
    })
}
