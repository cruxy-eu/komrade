//! Archiving and removing the open workspace: the question before it, and once more with what would be lost.
//!
//! Only the daemon knows what a workspace holds, and it says so by not ending it. So the first yes agrees to lose
//! nothing, and what the daemon says then is asked about by its paths.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use komrade_hq_shell::{Binding, Failure, Focus, ToastSubject};
use komrade_kernel::WorkspaceAddress;
use komrade_workspaces_api::{Consent, LeftBehind, ToGiveUp};

use crate::adding;
use crate::state::{InboxCommand, InboxEvent, InboxState};
use crate::tiles;
use crate::view::{self, TileSession};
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
    },
    /// It did not end: it holds this, and I did not agree to lose it.
    Holds(Box<ToGiveUp>),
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
    Close,
}

/// Every key of the question.
pub(crate) const QUESTION_KEYS: [Binding<InboxCommand>; 8] = [
    key("left", QuestionCommand::Other),
    key("right", QuestionCommand::Other),
    key("up", QuestionCommand::Other),
    key("down", QuestionCommand::Other),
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
    pub says: Vec<&'static str>,
    /// The sessions that end with it.
    pub sessions: Vec<TileSession>,
    /// What would be lost with it.
    pub holds: Vec<Held>,
    pub answers: Vec<AnswerView>,
    /// The place among them of the one I am at.
    pub at: usize,
}

/// Something that a workspace holds and that goes with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub path: String,
    /// What is there, or why that is not known.
    pub what: String,
    /// Whether its commits were merged, as far as anybody could say.
    pub merged: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerView {
    pub answer: Answer,
    pub title: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stage {
    /// It asks whether the workspace ends.
    Asks,
    /// The daemon was asked, and did not answer yet.
    Runs,
    /// It asks whether this may be lost.
    Holds(Box<ToGiveUp>),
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
            Stage::Asks | Stage::Holds(_) => &[Answer::Close, Answer::End],
            Stage::Runs => &[Answer::Close],
        }
    }
}

/// How far the daemon was asked to end a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    /// With nothing to lose.
    Plainly,
    /// The same once more, after I agreed to lose this: something may have come while I read what it is.
    Again(Box<ToGiveUp>),
    /// With my consent.
    WithConsent,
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
    said: BTreeSet<WorkspaceAddress>,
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
        self.question = Some(Question::at_stage(workspace, end, Stage::Asks));
        vec![InboxEvent::QuestionOpened]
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
            Stage::Asks => Asked::Plainly,
            Stage::Holds(agreed) => Asked::Again(agreed),
            Stage::Runs => return Vec::new(),
        };
        question.at = Answer::Close;
        let (workspace, end) = (question.workspace.clone(), question.end);
        let unsaid = self.said.remove(&workspace);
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
        let toast = match outcome {
            EndOutcome::Holds(now) => {
                if let Asked::Again(agreed) = &running.asked
                    && agreed.covers(&now)
                {
                    let running = Running {
                        end,
                        asked: Asked::WithConsent,
                    };
                    self.running.insert(workspace.clone(), running);
                    return vec![InboxEvent::EndChosen {
                        workspace,
                        end,
                        consent: now.consent(),
                    }];
                }
                if self.waits_for(&workspace) {
                    let asks = Question::at_stage(workspace, end, Stage::Holds(now));
                    self.question = Some(asks);
                    return Vec::new();
                }
                Some(words::holds_work(subject(&workspace), &workspace, end))
            }
            EndOutcome::Ended { left, nothing_at } => {
                let stays = words::what_stays(left.as_ref(), &nothing_at);
                stays.map(|what| words::ended_but(subject(&workspace), &workspace, end, what))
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
            self.said.insert(workspace);
            events.push(InboxEvent::Say(toast));
        }
        events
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
        Stage::Asks => (sessions, Vec::new()),
        Stage::Holds(to_give_up) => (sessions, words::held(to_give_up)),
        Stage::Runs => (Vec::new(), Vec::new()),
    };
    let answers = question.answers().iter().map(|answer| AnswerView {
        answer: *answer,
        title: words::answer(*answer, &question.stage, end),
    });
    Some(QuestionView {
        asks: words::asks(&question.workspace, &question.stage, end),
        says: words::becomes(&question.stage, end, knows),
        sessions,
        holds,
        answers: answers.collect(),
        at: question
            .answers()
            .iter()
            .position(|it| *it == question.at)
            .unwrap_or_default(),
    })
}
