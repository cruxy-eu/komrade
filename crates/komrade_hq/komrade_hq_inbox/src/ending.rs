//! Archiving and removing the open workspace: the question before it, and once more with what would be lost and the
//! agents that work.
//!
//! Only the daemon knows what a workspace holds, and it says so by not ending it. So the first yes agrees to lose
//! nothing and to cut off no agent, and what the daemon says then is asked about by its paths and its sessions.

use std::collections::BTreeMap;
use std::path::PathBuf;

use komrade_hq_shell::{Binding, Failure, Focus, Symbol, Timestamp, ToastSubject};
use komrade_kernel::WorkspaceAddress;
use komrade_review_api::Inbox;
use komrade_sessions_api::AgentState;
use komrade_workspaces_api::{Consent, LeftBehind, ToGiveUp};

use crate::adding;
use crate::homes::{SaidToasts, Says, Settling};
use crate::offers;
use crate::signs::Sign;
use crate::state::{InboxCommand, InboxEvent, InboxState};
use crate::tiles;
use crate::view::{self, Stands, TileSession, Tone};
use crate::words::{self, SessionsAreSaid};

/// What becomes of a workspace that ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceEnd {
    /// Its worktrees go, and its record stays.
    Archive,
    /// Its record goes too.
    Remove,
}

/// What came of asking the daemon to end a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndOutcome {
    Ended {
        /// The directory that held its worktrees, when it stays.
        left: Option<LeftBehind>,
        /// Where nothing was found of it, though it may be somewhere that cannot be read.
        nothing_at: Vec<PathBuf>,
        /// Where the files of a worktree stay, because its `.git` was gone.
        files_at: Vec<PathBuf>,
    },
    /// It did not end: it holds this, and I did not agree to give it up.
    Holds {
        to_give_up: Box<ToGiveUp>,
        /// How it began to end before, when that is not finished: the daemon goes on with it by itself.
        unfinished: Option<WorkspaceEnd>,
    },
    /// It did not end for another reason, or nobody knows whether it did.
    Failed(Failure),
}

/// An answer to the question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Close the question. What runs goes on, and nothing else is done.
    Close,
    /// End the workspace.
    End,
}

/// Something I did in the question while it is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionCommand {
    /// Go to the other answer.
    Other,
    /// Choose the answer I am at.
    Choose,
    ChooseAnswer(Answer),
    /// Scroll what stands above the answers.
    Scroll(Toward),
    Close,
}

impl QuestionCommand {
    /// Whether it goes on while I hold its key down.
    pub fn repeats(self) -> bool {
        matches!(self, Self::Scroll(_))
    }
}

/// Where what stands above the answers is scrolled to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
    /// A few lines up.
    Up,
    /// A few lines down.
    Down,
    /// Its first line, because the question is another one.
    Top,
}

/// Every key of the question.
pub(crate) const QUESTION_KEYS: [Binding<InboxCommand>; 8] = [
    key("left", QuestionCommand::Other),
    key("right", QuestionCommand::Other),
    key("up", QuestionCommand::Scroll(Toward::Up)),
    key("down", QuestionCommand::Scroll(Toward::Down)),
    key("tab", QuestionCommand::Other),
    key("shift-tab", QuestionCommand::Other),
    key("enter", QuestionCommand::Choose),
    key("escape", QuestionCommand::Close),
];

const fn key(key: &'static str, command: QuestionCommand) -> Binding<InboxCommand> {
    Binding {
        key,
        focus: Focus::Menu,
        command: InboxCommand::InTheQuestion(command),
    }
}

/// The question as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionView {
    pub asks: String,
    /// What becomes of the workspace, a sentence for each.
    pub says: Vec<String>,
    /// The sessions that end with it, with what their agents do as the daemon said it when it held them back, and
    /// with those first whose agents work since I agreed.
    pub sessions: Vec<EndingSession>,
    /// How much would be lost with it, when something would.
    pub loses: Option<String>,
    /// What that is, with what came since I agreed first.
    pub holds: Vec<Held>,
    pub answers: Vec<AnswerView>,
    /// The place among them of the one I am at.
    pub at: usize,
}

/// A session that ends with its workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndingSession {
    pub session: TileSession,
    /// When its agent came to hold the workspace back, which is before for one that does not.
    pub came: Came,
}

/// What becomes of something that a workspace holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goes {
    /// It goes with the workspace.
    Lost,
    /// It stays where it is, and komrade forgets it.
    Stays,
    /// It was not found, and komrade forgets it.
    Forgotten,
}

impl Goes {
    pub(crate) fn is_lost(self) -> bool {
        match self {
            Self::Lost => true,
            Self::Stays | Self::Forgotten => false,
        }
    }
}

/// Something that a workspace holds, for the question whether it ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub path: String,
    /// What is there, or why that is not known.
    pub what: String,
    /// Whether its commits were merged, as far as anybody could say.
    pub merged: Option<String>,
    pub goes: Goes,
    pub came: Came,
}

/// When something came that holds a workspace back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Came {
    /// Since I agreed to give up the rest, or it is more than it was then.
    Since,
    /// Before I was asked, or I agreed to give it up.
    Before,
}

impl Came {
    /// Whether I did not agree to give it up.
    pub(crate) fn is_new(self) -> bool {
        match self {
            Self::Since => true,
            Self::Before => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerView {
    pub answer: Answer,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stage {
    /// It asks whether the workspace ends.
    Asks {
        /// Since when the inbox has no row for the workspace, while it has none.
        missing_since: Option<Timestamp>,
    },
    /// The daemon was asked, and did not answer yet.
    Runs,
    /// It asks whether this may be given up.
    Holds(Holding),
}

/// What a workspace holds that has to be given up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Holding {
    now: Box<ToGiveUp>,
    agreed: Agreed,
    /// How it began to end before, when that is not finished.
    unfinished: Option<WorkspaceEnd>,
    /// Since when the inbox has no row for the workspace, while it has none.
    missing_since: Option<Timestamp>,
}

/// What I agreed to give up before the daemon held the workspace back this time.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Agreed {
    /// Nobody asked me yet.
    ToNothing,
    /// This, and HQ looked again before it sent my consent, so nothing went.
    BeforeTheEnd(Box<ToGiveUp>),
    /// This, and the daemon had my consent, so some of it may be gone.
    WithConsent(Box<ToGiveUp>),
}

/// Why I am asked for a consent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Because {
    /// The workspace holds something, and I did not agree to anything yet.
    ItHolds,
    /// More came before anything went.
    MoreCame,
    /// Something changed while the workspace ended.
    ItChanged,
}

impl Holding {
    pub(crate) fn because(&self) -> Because {
        match self.agreed {
            Agreed::ToNothing => Because::ItHolds,
            Agreed::BeforeTheEnd(_) => Because::MoreCame,
            Agreed::WithConsent(_) => Because::ItChanged,
        }
    }

    pub(crate) fn unfinished(&self) -> Option<WorkspaceEnd> {
        self.unfinished
    }

    /// Whether anything but the work of agents goes with it.
    pub(crate) fn loses_work(&self) -> bool {
        self.now.loses_work()
    }

    /// When `one` came, which is a part of what the workspace holds now.
    fn came(&self, one: &ToGiveUp) -> Came {
        match &self.agreed {
            Agreed::BeforeTheEnd(agreed) | Agreed::WithConsent(agreed) if !agreed.covers(one) => {
                Came::Since
            }
            _ => Came::Before,
        }
    }

    fn held(&self) -> Vec<Held> {
        let held = path_by_path(&self.now)
            .into_iter()
            .flat_map(|one| words::held(&one, self.came(&one)));
        let mut held: Vec<Held> = held.collect();
        held.sort_by_key(|it| it.came);
        held
    }

    /// `sessions`, and each that the daemon named, which says what its agent does.
    fn sessions(&self, sessions: Vec<TileSession>) -> Vec<EndingSession> {
        let works = Stands {
            says: words::agent(AgentState::Working),
            tone: Tone::Sign(Sign::Works),
            since: None,
        };
        let may_work = Stands {
            says: Some(words::MAY_WORK),
            tone: Tone::Quiet,
            since: None,
        };
        let working = self.now.working.iter().map(|it| {
            let one = ToGiveUp {
                working: vec![it.clone()],
                ..ToGiveUp::default()
            };
            (it, works, self.came(&one))
        });
        let may_work = self.now.may_work.iter().map(|it| {
            let one = ToGiveUp {
                may_work: vec![it.clone()],
                ..ToGiveUp::default()
            };
            (it, may_work, self.came(&one))
        });
        let mut ending = known_before(sessions);
        for (there, stands, came) in working.chain(may_work) {
            match ending.iter_mut().find(|it| it.session.id == there.id) {
                Some(known) => {
                    known.session.stands = Some(stands);
                    known.came = came;
                }
                None => ending.push(EndingSession {
                    session: TileSession {
                        id: there.id.clone(),
                        name: there.terminal.clone(),
                        about: None,
                        stands: Some(stands),
                        terminal: None,
                    },
                    came,
                }),
            }
        }
        ending.sort_by_key(|it| it.came);
        ending
    }
}

fn known_before(sessions: Vec<TileSession>) -> Vec<EndingSession> {
    let before = sessions.into_iter().map(|session| EndingSession {
        session,
        came: Came::Before,
    });
    before.collect()
}

/// Each path of `all` by itself, and no session.
fn path_by_path(all: &ToGiveUp) -> Vec<ToGiveUp> {
    let ToGiveUp {
        work,
        nested,
        worktrees,
        not_read,
        not_found,
        without_git,
        working: _,
        may_work: _,
    } = all.clone();
    let nothing = ToGiveUp::default;
    let work = work.into_iter().map(|it| ToGiveUp {
        work: vec![it],
        ..nothing()
    });
    let nested = nested.into_iter().map(|it| ToGiveUp {
        nested: vec![it],
        ..nothing()
    });
    let worktrees = worktrees.into_iter().map(|it| ToGiveUp {
        worktrees: vec![it],
        ..nothing()
    });
    let not_read = not_read.into_iter().map(|it| ToGiveUp {
        not_read: vec![it],
        ..nothing()
    });
    let not_found = not_found.into_iter().map(|it| ToGiveUp {
        not_found: vec![it],
        ..nothing()
    });
    let without_git = without_git.into_iter().map(|it| ToGiveUp {
        without_git: vec![it],
        ..nothing()
    });
    work.chain(nested)
        .chain(worktrees)
        .chain(not_read)
        .chain(not_found)
        .chain(without_git)
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Question {
    workspace: WorkspaceAddress,
    end: WorkspaceEnd,
    stage: Stage,
    at: Answer,
}

impl Question {
    /// The question at `stage`, where I am at the answer that ends nothing.
    fn at_stage(workspace: WorkspaceAddress, end: WorkspaceEnd, stage: Stage) -> Self {
        Self {
            workspace,
            end,
            stage,
            at: Answer::Close,
        }
    }

    fn answers(&self) -> &'static [Answer] {
        match self.stage {
            Stage::Asks { .. } | Stage::Holds(_) => &[Answer::Close, Answer::End],
            Stage::Runs => &[Answer::Close],
        }
    }
}

/// How far the daemon was asked to end a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    /// With nothing to lose.
    Plainly,
    /// The same once more, after I agreed to give this up: something may have come while I read what it is.
    Again(Box<ToGiveUp>),
    /// With my consent to give this up.
    WithConsent(Box<ToGiveUp>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Running {
    end: WorkspaceEnd,
    asked: Asked,
}

/// The workspaces that one window ends, and its question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Endings {
    question: Option<Question>,
    running: BTreeMap<WorkspaceAddress, Running>,
    /// Those of which a toast says how it went.
    said: SaidToasts<WorkspaceAddress>,
}

fn subject(workspace: &WorkspaceAddress) -> ToastSubject {
    ToastSubject::new(format!("ending:{workspace}"))
}

impl Endings {
    pub(crate) fn is_asking(&self) -> bool {
        self.question.is_some()
    }

    /// Opens the question whether `workspace` ends.
    pub(crate) fn open(
        &mut self,
        workspace: WorkspaceAddress,
        end: WorkspaceEnd,
    ) -> Vec<InboxEvent> {
        let asks = Stage::Asks {
            missing_since: None,
        };
        self.question = Some(Question::at_stage(workspace, end, asks));
        vec![
            InboxEvent::QuestionOpened,
            InboxEvent::QuestionScrolled(Toward::Top),
        ]
    }

    pub(crate) fn run(&mut self, command: QuestionCommand) -> Vec<InboxEvent> {
        let Some(question) = &mut self.question else {
            return Vec::new();
        };
        let answer = match command {
            QuestionCommand::Other => {
                let mut answers = question.answers().iter();
                if let Some(other) = answers.find(|it| **it != question.at) {
                    question.at = *other;
                }
                return Vec::new();
            }
            QuestionCommand::Scroll(toward) => return vec![InboxEvent::QuestionScrolled(toward)],
            QuestionCommand::Choose => question.at,
            QuestionCommand::ChooseAnswer(answer) => answer,
            QuestionCommand::Close => Answer::Close,
        };
        // A click may have been for an answer that is no longer there.
        if !question.answers().contains(&answer) {
            return Vec::new();
        }
        match answer {
            Answer::Close => self.close(),
            Answer::End => self.agreed(),
        }
    }

    fn close(&mut self) -> Vec<InboxEvent> {
        let was_open = self.question.take();
        was_open
            .map(|_| InboxEvent::QuestionClosed)
            .into_iter()
            .collect()
    }

    fn agreed(&mut self) -> Vec<InboxEvent> {
        let Some(question) = &mut self.question else {
            return Vec::new();
        };
        let asked = match std::mem::replace(&mut question.stage, Stage::Runs) {
            Stage::Asks { .. } => Asked::Plainly,
            Stage::Holds(holding) => Asked::Again(holding.now),
            Stage::Runs => return Vec::new(),
        };
        question.at = Answer::Close;
        let (workspace, end) = (question.workspace.clone(), question.end);
        let unsaid = self.said.unsay(&workspace);
        let unsay = unsaid.then(|| InboxEvent::Unsay(subject(&workspace)));
        let running = Running { end, asked };
        self.running.insert(workspace.clone(), running);
        let chosen = InboxEvent::EndChosen {
            workspace,
            end,
            consent: Consent::default(),
        };
        unsay.into_iter().chain([chosen]).collect()
    }

    /// Takes in what came of asking the daemon to end `workspace`.
    pub(crate) fn answer(
        &mut self,
        workspace: WorkspaceAddress,
        outcome: EndOutcome,
    ) -> Vec<InboxEvent> {
        let Some(running) = self.running.remove(&workspace) else {
            return Vec::new();
        };
        let end = running.end;
        let says = match &outcome {
            EndOutcome::Failed(Failure::NotKnown { .. }) => Says::NobodyKnows,
            EndOutcome::Failed(Failure::NotDone { .. })
            | EndOutcome::Holds { .. }
            | EndOutcome::Ended { .. } => Says::HowItWent,
        };
        let toast = match outcome {
            EndOutcome::Holds {
                to_give_up: now,
                unfinished,
            } => {
                let agreed = match running.asked {
                    Asked::Again(agreed) if agreed.covers(&now) => {
                        let consent = now.consent();
                        let asked = Asked::WithConsent(now);
                        let running = Running { end, asked };
                        self.running.insert(workspace.clone(), running);
                        return vec![InboxEvent::EndChosen {
                            workspace,
                            end,
                            consent,
                        }];
                    }
                    Asked::Again(agreed) => Agreed::BeforeTheEnd(agreed),
                    Asked::WithConsent(agreed) => Agreed::WithConsent(agreed),
                    Asked::Plainly => Agreed::ToNothing,
                };
                if self.waits_for(&workspace) {
                    let holds = Stage::Holds(Holding {
                        now,
                        agreed,
                        unfinished,
                        missing_since: None,
                    });
                    self.question = Some(Question::at_stage(workspace, end, holds));
                    return vec![InboxEvent::QuestionScrolled(Toward::Top)];
                }
                Some(words::holds_back(
                    subject(&workspace),
                    &workspace,
                    end,
                    &now,
                    unfinished,
                ))
            }
            EndOutcome::Ended {
                left,
                nothing_at,
                files_at,
            } => {
                let about = subject(&workspace);
                match words::what_stays(left.as_ref(), &nothing_at, &files_at) {
                    Some(what) => Some(words::ended_but(about, &workspace, end, what)),
                    // The question closes, which says it.
                    None if self.waits_for(&workspace) => None,
                    None => Some(words::ended(about, &workspace, end)),
                }
            }
            EndOutcome::Failed(failure) => {
                let about = subject(&workspace);
                Some(words::did_not_end(about, &workspace, end, failure))
            }
        };
        let mut events = match self.waits_for(&workspace) {
            true => self.close(),
            false => Vec::new(),
        };
        if let Some(toast) = toast {
            self.said.say(workspace, says);
            events.push(InboxEvent::Say(toast));
        }
        events
    }

    /// Lets go of what `inbox` settles: a workspace that is gone did end. So a toast that nobody knows is over, and so is
    /// the question whether it ends.
    pub(crate) fn settle(
        &mut self,
        inbox: &Inbox,
        settling: &Settling,
        now: Timestamp,
    ) -> Vec<InboxEvent> {
        let has_a_row = |it: &WorkspaceAddress| adding::row_of(inbox, it).is_some();
        // An end is done only when its row is gone.
        let over = self.said.settle(|_| false, has_a_row, settling, now);
        let unsay = over.iter().map(|it| InboxEvent::Unsay(subject(it)));
        let mut events: Vec<_> = unsay.collect();
        if let Some(question) = &mut self.question {
            let is_gone = match &mut question.stage {
                Stage::Asks { missing_since } | Stage::Holds(Holding { missing_since, .. }) => {
                    match has_a_row(&question.workspace) {
                        true => {
                            *missing_since = None;
                            false
                        }
                        false => settling.is_gone(*missing_since.get_or_insert(now), now),
                    }
                }
                // What comes of the end closes it.
                Stage::Runs => false,
            };
            if is_gone {
                self.question = None;
                events.push(InboxEvent::QuestionClosedByItself);
            }
        }
        events
    }

    /// When the first of those that the inbox has no more is gone.
    pub(crate) fn wakes_at(&self, settling: &Settling) -> Option<Timestamp> {
        let missing = self.question.as_ref().and_then(|it| match &it.stage {
            Stage::Asks { missing_since } => *missing_since,
            Stage::Holds(holding) => holding.missing_since,
            Stage::Runs => None,
        });
        let question = missing.and_then(|since| settling.gone_at(since));
        self.said
            .wakes_at(settling)
            .into_iter()
            .chain(question)
            .min()
    }

    /// Whether the question is open and waits for what comes of ending `workspace`.
    fn waits_for(&self, workspace: &WorkspaceAddress) -> bool {
        let question = self.question.as_ref();
        question.is_some_and(|it| it.workspace == *workspace && it.stage == Stage::Runs)
    }
}

/// The open workspace, when I can ask to end it.
pub(crate) fn may_end(inbox: &InboxState) -> Option<WorkspaceAddress> {
    let row = inbox.open_tile()?;
    let workspace = adding::address_of(row).filter(|_| !tiles::has_no_workspace(row))?;
    (!inbox.endings().running.contains_key(&workspace)).then_some(workspace)
}

pub(crate) fn view(inbox: &InboxState) -> Option<QuestionView> {
    let question = inbox.endings().question.as_ref()?;
    let end = question.end;
    let knows = match inbox.listing(&[]).said_sessions {
        Some(_) => SessionsAreSaid::Yes,
        None => SessionsAreSaid::No,
    };
    let sessions = adding::row_of(inbox.inbox(), &question.workspace)
        .map(|row| view::tile_sessions(row, inbox.listing(&[]).sessions))
        .unwrap_or_default();
    let (sessions, holds) = match &question.stage {
        Stage::Asks { .. } => (known_before(sessions), Vec::new()),
        Stage::Holds(holding) => (holding.sessions(sessions), holding.held()),
        Stage::Runs => (Vec::new(), Vec::new()),
    };
    let mut says = words::becomes(&question.stage, end, knows);
    if let Stage::Holds(holding) = &question.stage {
        says.extend(words::agents(&holding.now, who_works(inbox, &holding.now)));
    }
    let answers = question.answers().iter().map(|answer| AnswerView {
        answer: *answer,
        title: words::answer(*answer, &question.stage, end, words::lost(&holds)),
    });
    let answers = answers.collect();
    Some(QuestionView {
        asks: words::asks(&question.workspace, &question.stage, end),
        says,
        sessions,
        loses: words::loses(&holds),
        holds,
        answers,
        at: question
            .answers()
            .iter()
            .position(|it| *it == question.at)
            .unwrap_or_default(),
    })
}

fn who_works(inbox: &InboxState, to_give_up: &ToGiveUp) -> words::Works {
    let said = inbox.listing(&[]).said_sessions;
    let is_claude = |id| offers::symbol(said.and_then(|said| said.get(id))) == Symbol::Claude;
    match to_give_up.working.iter().all(|it| is_claude(&it.id)) {
        true => words::Works::Claude,
        false => words::Works::AnAgent,
    }
}
