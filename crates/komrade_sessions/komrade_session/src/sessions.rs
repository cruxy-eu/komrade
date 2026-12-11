//! The sessions of one machine as a state machine.
//!
//! [`Sessions::handle`] takes what happened and returns what should happen, and does none of it.
//! A request is answered in steps: each step is an output that asks a contract for something,
//! and the edge comes back with how that went, under the ticket of the request.
//! What it holds between two inputs is read through its views, which change nothing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

use chrono::{DateTime, FixedOffset, Utc};
use komrade_kernel::SessionId;

use crate::contracts::{
    EndTerminalError, Runs, SessionStoreError, Show, ShowTerminalError, StartTerminal,
    StartTerminalError,
};
use crate::lobby::{Bulletin, Lobby};
use crate::matcher::SessionMatch;
use crate::owner::Owner;
use crate::session::Session;
use crate::terminal::TerminalName;

/// The sessions of this machine: their records, and what the machine last said of their terminals.
#[derive(Debug, Default)]
pub struct Sessions {
    /// The newest first.
    records: Vec<Session>,
    live: BTreeSet<TerminalName>,
    gone: BTreeSet<PathBuf>,
    pending: BTreeMap<Ticket, Pending>,
}

/// What names one request, from when it is asked until it is answered. The edge hands it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ticket(pub u64);

/// What the machine sees of the sessions now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sight {
    /// The terminals that are alive.
    pub live: BTreeSet<TerminalName>,
    /// The directories of sessions that are no more.
    pub gone: BTreeSet<PathBuf>,
}

/// Everything that can happen to the sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// What the store keeps, read whole. It replaces what was there.
    Loaded { sessions: Vec<Session> },
    /// What the machine sees now. It replaces what it saw.
    Seen { sight: Sight },
    /// Someone asks something, under a ticket of their own.
    Asked { ticket: Ticket, request: Request },
    /// How keeping a record went.
    Saved {
        ticket: Ticket,
        result: Result<(), SessionStoreError>,
    },
    /// How removing a record went.
    Removed {
        ticket: Ticket,
        result: Result<(), SessionStoreError>,
    },
    /// How starting a terminal went.
    Started {
        ticket: Ticket,
        result: Result<(), StartTerminalError>,
    },
    /// How showing a terminal went.
    Shown {
        ticket: Ticket,
        result: Result<(), ShowTerminalError>,
    },
    /// How ending a terminal went.
    Ended {
        ticket: Ticket,
        result: Result<(), EndTerminalError>,
    },
}

/// What can be asked of the sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Show the one session that `query` matches, starting its terminal again first when it is down.
    Open { query: String, how: Show },
    /// Start a session in a directory.
    Start(StartSession),
    /// End a session: forget it, and end its terminal last.
    End { id: SessionId, caller: Caller },
    /// Forget sessions, and end their terminals first.
    Forget { ids: Vec<SessionId> },
    /// Let go of who started a session, so it lives on as a plain one.
    Orphan { id: SessionId },
}

/// A session to start, with its terminal: my shell in `directory`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartSession {
    pub id: SessionId,
    pub directory: PathBuf,
    pub branch: String,
    pub prompt: String,
    pub source_path: Option<PathBuf>,
    pub source_branch: Option<String>,
    pub owner: Option<Owner>,
    /// How to show it once it runs, or not at all.
    pub show: Option<Show>,
}

/// Where whoever asks to end a session is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Caller {
    /// In no terminal, or one that cannot be named.
    #[default]
    Elsewhere,
    /// In the terminal `terminal`, at `now` where they are.
    /// When that is the terminal that ends, its clients go to `lobby` first, so that the window stays open.
    InSession {
        terminal: TerminalName,
        lobby: Lobby,
        now: DateTime<FixedOffset>,
    },
}

/// Everything the sessions want done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Keep this record. [`Input::Saved`] says how it went.
    Save { ticket: Ticket, session: Session },
    /// Remove the record of `id`. [`Input::Removed`] says how it went.
    Remove { ticket: Ticket, id: SessionId },
    /// Start a terminal. [`Input::Started`] says how it went.
    Start {
        ticket: Ticket,
        start: StartTerminal,
    },
    /// Show a terminal. [`Input::Shown`] says how it went.
    Show {
        ticket: Ticket,
        name: TerminalName,
        how: Show,
    },
    /// End a terminal. [`Input::Ended`] says how it went.
    End { ticket: Ticket, name: TerminalName },
    /// Send the clients of a terminal to the lobby. Nothing comes back: when it fails, the clients close with the
    /// terminal, as they would without a lobby.
    EnterLobby(EnterLobby),
    /// The answer to the request of `ticket`, which is done.
    Answer { ticket: Ticket, answer: Answer },
    /// Something happened to a session.
    Event(SessionsEvent),
    /// An input under `ticket` that no request waits for.
    Unexpected { ticket: Ticket },
}

/// Sending the clients of `from` to the lobby: start the lobby when `start` says so, announce `bulletin` there, and
/// send the clients over, in that order. When the lobby cannot be started, nothing more is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnterLobby {
    pub from: TerminalName,
    pub lobby: TerminalName,
    pub start: Option<StartTerminal>,
    pub bulletin: Bulletin,
}

/// The answer to a request, one kind for each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Opened(Result<Opened, OpenSessionError>),
    Started(Result<Session, StartSessionError>),
    Ended(Result<Session, EndSessionError>),
    Forgotten(Result<Vec<Session>, ForgetSessionsError>),
    Orphaned(Result<Session, OrphanSessionError>),
}

/// A session that was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub session: Session,
    /// Its terminal was down, and started again.
    pub restarted: bool,
}

/// What the sessions say happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionsEvent {
    SessionStarted { session: Session },
    SessionEnded { session: Session },
}

/// How the terminal of a session stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalState {
    /// Its terminal runs.
    Live,
    /// Its terminal is gone, and its directory is there: opening it starts it again.
    Down,
    /// Its directory is gone.
    Gone,
}

/// Why no one session matches a query.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FindSessionError {
    #[error("no session matches `{query}`")]
    NotFound { query: String },
    #[error("{} sessions match `{query}`", sessions.len())]
    Ambiguous {
        query: String,
        sessions: Vec<Session>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenSessionError {
    #[error("no session matches `{query}`")]
    NotFound { query: String },
    #[error("{} sessions match `{query}`", sessions.len())]
    Ambiguous {
        query: String,
        sessions: Vec<Session>,
    },
    #[error("the directory of the session `{id}` is gone: `{}`", path.display())]
    Gone { id: SessionId, path: PathBuf },
    #[error("the terminal `{name}` was down and could not be started again: {reason}")]
    NotRestarted { name: TerminalName, reason: String },
    #[error("the terminal `{name}` could not be shown: {reason}")]
    NotShown {
        name: TerminalName,
        how: Show,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartSessionError {
    #[error("the session could not be kept: {reason}")]
    NotSaved { reason: String },
    #[error("the terminal `{name}` could not be started: {reason}")]
    NotStarted { name: TerminalName, reason: String },
    #[error("the terminal `{name}` could not be shown: {reason}")]
    NotShown { name: TerminalName, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EndSessionError {
    #[error("no session has the ID `{id}`")]
    NotKnown { id: SessionId },
    #[error("the session `{id}` could not be forgotten: {reason}")]
    NotForgotten { id: SessionId, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgetSessionsError {
    #[error("no session has the ID `{id}`")]
    NotKnown { id: SessionId },
    #[error("the session `{id}` could not be forgotten: {reason}")]
    NotForgotten { id: SessionId, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OrphanSessionError {
    #[error("no session has the ID `{id}`")]
    NotKnown { id: SessionId },
    #[error("the session `{id}` could not be kept: {reason}")]
    NotSaved { id: SessionId, reason: String },
}

/// What a request comes to when it is asked: steps to take, or an answer at once.
enum Plan {
    Steps(Box<Pending>),
    Answer(Box<Answer>),
}

impl Plan {
    fn steps(pending: Pending) -> Self {
        Self::Steps(Box::new(pending))
    }

    fn answer(answer: Answer) -> Self {
        Self::Answer(Box::new(answer))
    }
}

/// A request that is under way: what it is about, and the steps that are left.
#[derive(Debug)]
struct Pending {
    about: About,
    current: Option<Step>,
    steps: VecDeque<Step>,
}

/// What a request is about, which its answer and its errors are made from.
#[derive(Debug)]
enum About {
    Open { session: Session, restarted: bool },
    Start { session: Session },
    End { session: Session },
    Forget { sessions: Vec<Session> },
    Orphan { session: Session },
}

#[derive(Debug, Clone)]
enum Step {
    Save(Session),
    Remove(Session),
    Start(StartTerminal),
    Show(TerminalName, Show),
    /// Its failure is let go: the terminal may have ended by itself.
    End(TerminalName),
    EnterLobby(EnterLobby),
}

impl Sessions {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes one input, and returns what should happen, in order.
    pub fn handle(&mut self, input: Input, now: DateTime<Utc>) -> Vec<Output> {
        match input {
            Input::Loaded { sessions } => {
                self.records = sessions;
                self.records
                    .sort_by_key(|session| std::cmp::Reverse(session.created_at));
                Vec::new()
            }
            Input::Seen { sight } => {
                self.live = sight.live;
                self.gone = sight.gone;
                Vec::new()
            }
            Input::Asked { ticket, request } => self.asked(ticket, request, now),
            Input::Saved { ticket, result } => {
                self.carried(ticket, Done::Saved, result.map_err(|e| e.reason))
            }
            Input::Removed { ticket, result } => {
                self.carried(ticket, Done::Removed, result.map_err(|e| e.reason))
            }
            Input::Started { ticket, result } => {
                self.carried(ticket, Done::Started, result.map_err(|e| e.reason))
            }
            Input::Shown { ticket, result } => {
                self.carried(ticket, Done::Shown, result.map_err(|e| e.reason))
            }
            Input::Ended { ticket, result } => {
                self.carried(ticket, Done::Ended, result.map_err(|e| e.reason))
            }
        }
    }

    /// Every session, the newest first.
    pub fn records(&self) -> &[Session] {
        &self.records
    }

    /// The one session that `query` matches: by its ID or the start of it, its directory, its branch, or the words
    /// of its prompt, in that order.
    pub fn find(&self, query: &str) -> Result<&Session, FindSessionError> {
        match self.records.find_matches(query).as_slice() {
            [] => Err(FindSessionError::NotFound {
                query: query.to_owned(),
            }),
            [session] => Ok(session),
            several => Err(FindSessionError::Ambiguous {
                query: query.to_owned(),
                sessions: several.iter().map(|session| (*session).clone()).collect(),
            }),
        }
    }

    /// How the terminal of `session` stands.
    pub fn state_of(&self, session: &Session) -> TerminalState {
        if self.gone.contains(&session.path) {
            TerminalState::Gone
        } else if self.live.contains(&session.terminal()) {
            TerminalState::Live
        } else {
            TerminalState::Down
        }
    }

    /// The session that `owner` started, and whose directory is there.
    pub fn by_owner(&self, owner: &Owner) -> Option<&Session> {
        self.records.iter().find(|session| {
            session.owner.as_ref() == Some(owner) && self.state_of(session) != TerminalState::Gone
        })
    }

    /// The session whose terminal is `name`.
    pub fn of_terminal(&self, name: &TerminalName) -> Option<&Session> {
        self.records
            .iter()
            .find(|session| &session.terminal() == name)
    }

    /// The sessions whose directory is gone.
    pub fn gone(&self) -> Vec<&Session> {
        self.records
            .iter()
            .filter(|session| self.state_of(session) == TerminalState::Gone)
            .collect()
    }

    fn asked(&mut self, ticket: Ticket, request: Request, now: DateTime<Utc>) -> Vec<Output> {
        if self.pending.contains_key(&ticket) {
            return vec![Output::Unexpected { ticket }];
        }
        let planned = match request {
            Request::Open { query, how } => self.open(&query, how),
            Request::Start(start) => Plan::Steps(Box::new(self.start(start, now))),
            Request::End { id, caller } => self.end(&id, &caller),
            Request::Forget { ids } => self.forget(&ids),
            Request::Orphan { id } => self.orphan(&id),
        };
        match planned {
            Plan::Steps(pending) => {
                self.pending.insert(ticket, *pending);
                self.advance(ticket)
            }
            Plan::Answer(answer) => vec![Output::Answer {
                ticket,
                answer: *answer,
            }],
        }
    }

    fn open(&self, query: &str, how: Show) -> Plan {
        let session = match self.find(query) {
            Ok(session) => session.clone(),
            Err(FindSessionError::NotFound { query }) => {
                return Plan::answer(Answer::Opened(Err(OpenSessionError::NotFound { query })));
            }
            Err(FindSessionError::Ambiguous { query, sessions }) => {
                return Plan::answer(Answer::Opened(Err(OpenSessionError::Ambiguous {
                    query,
                    sessions,
                })));
            }
        };
        let name = session.terminal();
        match self.state_of(&session) {
            TerminalState::Gone => Plan::answer(Answer::Opened(Err(OpenSessionError::Gone {
                id: session.id,
                path: session.path,
            }))),
            TerminalState::Live => Plan::steps(Pending::of(
                About::Open {
                    session,
                    restarted: false,
                },
                [Step::Show(name, how)],
            )),
            TerminalState::Down => {
                let restarted = Session {
                    terminal: Some(name.clone()),
                    ..session
                };
                Plan::steps(Pending::of(
                    About::Open {
                        session: restarted.clone(),
                        restarted: true,
                    },
                    [
                        Step::Start(StartTerminal {
                            name: name.clone(),
                            directory: restarted.path.clone(),
                            runs: Runs::Shell,
                        }),
                        Step::Save(restarted),
                        Step::Show(name, how),
                    ],
                ))
            }
        }
    }

    fn start(&self, start: StartSession, now: DateTime<Utc>) -> Pending {
        let name = TerminalName::for_directory(&start.directory).free_among(&self.live);
        let session = Session {
            id: start.id,
            path: start.directory,
            branch: start.branch,
            prompt: start.prompt,
            created_at: now,
            source_path: start.source_path,
            source_branch: start.source_branch,
            terminal: Some(name.clone()),
            owner: start.owner,
        };
        let mut steps = vec![
            Step::Save(session.clone()),
            Step::Start(StartTerminal {
                name: name.clone(),
                directory: session.path.clone(),
                runs: Runs::Shell,
            }),
        ];
        if let Some(how) = start.show {
            steps.push(Step::Show(name, how));
        }
        Pending::of(About::Start { session }, steps)
    }

    fn end(&self, id: &SessionId, caller: &Caller) -> Plan {
        let Some(session) = self.record(id) else {
            return Plan::answer(Answer::Ended(Err(EndSessionError::NotKnown {
                id: id.clone(),
            })));
        };
        let name = session.terminal();
        let mut steps = vec![Step::Remove(session.clone())];
        // Last, because the caller may be running inside this terminal: a komrade that ends with it has already
        // cleaned up.
        if self.live.contains(&name) {
            if let Caller::InSession {
                terminal,
                lobby,
                now,
            } = caller
                && *terminal == name
            {
                steps.push(Step::EnterLobby(self.enter_lobby(session, lobby, *now)));
            }
            steps.push(Step::End(name));
        }
        Plan::steps(Pending::of(
            About::End {
                session: session.clone(),
            },
            steps,
        ))
    }

    fn enter_lobby(
        &self,
        leaving: &Session,
        lobby: &Lobby,
        now: DateTime<FixedOffset>,
    ) -> EnterLobby {
        let name = Lobby::name();
        let today = now.date_naive();
        let started_today = self
            .records
            .iter()
            .filter(|session| session.id != leaving.id)
            .filter(|session| session.created_at.with_timezone(now.offset()).date_naive() == today)
            .count();
        let from = leaving.terminal();
        EnterLobby {
            bulletin: Bulletin::of_removal(&from, now, started_today),
            start: (!self.live.contains(&name)).then(|| StartTerminal {
                name: name.clone(),
                directory: lobby.cwd.clone(),
                runs: Runs::Command {
                    command: lobby.command.clone(),
                },
            }),
            from,
            lobby: name,
        }
    }

    fn forget(&self, ids: &[SessionId]) -> Plan {
        let mut sessions = Vec::new();
        let mut steps = Vec::new();
        for id in ids {
            let Some(session) = self.record(id) else {
                return Plan::answer(Answer::Forgotten(Err(ForgetSessionsError::NotKnown {
                    id: id.clone(),
                })));
            };
            let name = session.terminal();
            if self.live.contains(&name) {
                steps.push(Step::End(name));
            }
            steps.push(Step::Remove(session.clone()));
            sessions.push(session.clone());
        }
        Plan::steps(Pending::of(About::Forget { sessions }, steps))
    }

    fn orphan(&self, id: &SessionId) -> Plan {
        let Some(session) = self.record(id) else {
            return Plan::answer(Answer::Orphaned(Err(OrphanSessionError::NotKnown {
                id: id.clone(),
            })));
        };
        let orphaned = Session {
            owner: None,
            ..session.clone()
        };
        Plan::steps(Pending::of(
            About::Orphan {
                session: orphaned.clone(),
            },
            [Step::Save(orphaned)],
        ))
    }

    fn record(&self, id: &SessionId) -> Option<&Session> {
        self.records.iter().find(|session| &session.id == id)
    }

    /// Hands out the next step of the request of `ticket`, or its answer when no step is left.
    fn advance(&mut self, ticket: Ticket) -> Vec<Output> {
        let mut outputs = Vec::new();
        let Some(pending) = self.pending.get_mut(&ticket) else {
            return vec![Output::Unexpected { ticket }];
        };
        loop {
            match pending.steps.pop_front() {
                Some(Step::EnterLobby(enter)) => outputs.push(Output::EnterLobby(enter)),
                Some(step) => {
                    outputs.push(step.output(ticket));
                    pending.current = Some(step);
                    return outputs;
                }
                None => break,
            }
        }
        let pending = self
            .pending
            .remove(&ticket)
            .expect("the request is pending");
        outputs.extend(pending.about.succeeded(ticket));
        outputs
    }

    /// How the current step of the request of `ticket` went.
    fn carried(&mut self, ticket: Ticket, done: Done, result: Result<(), String>) -> Vec<Output> {
        let Some(pending) = self.pending.get_mut(&ticket) else {
            return vec![Output::Unexpected { ticket }];
        };
        let Some(step) = pending.current.take_if(|step| step.is(done)) else {
            return vec![Output::Unexpected { ticket }];
        };
        match result {
            Ok(()) => {
                self.apply(&step);
                self.advance(ticket)
            }
            Err(_) if matches!(step, Step::End(_)) => self.advance(ticket),
            Err(reason) => {
                let pending = self
                    .pending
                    .remove(&ticket)
                    .expect("the request is pending");
                vec![Output::Answer {
                    ticket,
                    answer: pending.about.failed(&step, reason),
                }]
            }
        }
    }

    /// What a step that went well changes in what the sessions hold.
    fn apply(&mut self, step: &Step) {
        match step {
            Step::Save(session) => {
                self.records.retain(|kept| kept.id != session.id);
                self.records.push(session.clone());
                self.records
                    .sort_by_key(|session| std::cmp::Reverse(session.created_at));
            }
            Step::Remove(session) => self.records.retain(|kept| kept.id != session.id),
            Step::Start(start) => {
                self.live.insert(start.name.clone());
            }
            Step::End(name) => {
                self.live.remove(name);
            }
            Step::Show(..) | Step::EnterLobby(_) => {}
        }
    }
}

/// Which input came back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Done {
    Saved,
    Removed,
    Started,
    Shown,
    Ended,
}

impl Pending {
    fn of(about: About, steps: impl IntoIterator<Item = Step>) -> Self {
        Self {
            about,
            current: None,
            steps: steps.into_iter().collect(),
        }
    }
}

impl Step {
    fn output(&self, ticket: Ticket) -> Output {
        match self {
            Step::Save(session) => Output::Save {
                ticket,
                session: session.clone(),
            },
            Step::Remove(session) => Output::Remove {
                ticket,
                id: session.id.clone(),
            },
            Step::Start(start) => Output::Start {
                ticket,
                start: start.clone(),
            },
            Step::Show(name, how) => Output::Show {
                ticket,
                name: name.clone(),
                how: *how,
            },
            Step::End(name) => Output::End {
                ticket,
                name: name.clone(),
            },
            Step::EnterLobby(enter) => Output::EnterLobby(enter.clone()),
        }
    }

    fn is(&self, done: Done) -> bool {
        matches!(
            (self, done),
            (Step::Save(_), Done::Saved)
                | (Step::Remove(_), Done::Removed)
                | (Step::Start(_), Done::Started)
                | (Step::Show(..), Done::Shown)
                | (Step::End(_), Done::Ended)
        )
    }
}

impl About {
    fn succeeded(self, ticket: Ticket) -> Vec<Output> {
        let answer = |answer| Output::Answer { ticket, answer };
        match self {
            About::Open { session, restarted } => {
                vec![answer(Answer::Opened(Ok(Opened { session, restarted })))]
            }
            About::Start { session } => vec![
                Output::Event(SessionsEvent::SessionStarted {
                    session: session.clone(),
                }),
                answer(Answer::Started(Ok(session))),
            ],
            About::End { session } => vec![
                Output::Event(SessionsEvent::SessionEnded {
                    session: session.clone(),
                }),
                answer(Answer::Ended(Ok(session))),
            ],
            About::Forget { sessions } => {
                let mut outputs: Vec<Output> = sessions
                    .iter()
                    .map(|session| {
                        Output::Event(SessionsEvent::SessionEnded {
                            session: session.clone(),
                        })
                    })
                    .collect();
                outputs.push(answer(Answer::Forgotten(Ok(sessions))));
                outputs
            }
            About::Orphan { session } => vec![answer(Answer::Orphaned(Ok(session)))],
        }
    }

    /// The answer when `step` failed with `reason`.
    fn failed(self, step: &Step, reason: String) -> Answer {
        match (self, step) {
            (About::Open { .. }, Step::Show(name, how)) => {
                Answer::Opened(Err(OpenSessionError::NotShown {
                    name: name.clone(),
                    how: *how,
                    reason,
                }))
            }
            (About::Open { session, .. }, _) => {
                Answer::Opened(Err(OpenSessionError::NotRestarted {
                    name: session.terminal(),
                    reason,
                }))
            }
            (About::Start { .. }, Step::Save(_)) => {
                Answer::Started(Err(StartSessionError::NotSaved { reason }))
            }
            (About::Start { .. }, Step::Show(name, _)) => {
                Answer::Started(Err(StartSessionError::NotShown {
                    name: name.clone(),
                    reason,
                }))
            }
            (About::Start { session }, _) => Answer::Started(Err(StartSessionError::NotStarted {
                name: session.terminal(),
                reason,
            })),
            (About::End { session }, _) => Answer::Ended(Err(EndSessionError::NotForgotten {
                id: session.id,
                reason,
            })),
            (About::Forget { .. }, step) => {
                Answer::Forgotten(Err(ForgetSessionsError::NotForgotten {
                    id: step
                        .session_id()
                        .expect("only removing a record fails a forgetting"),
                    reason,
                }))
            }
            (About::Orphan { session }, _) => Answer::Orphaned(Err(OrphanSessionError::NotSaved {
                id: session.id,
                reason,
            })),
        }
    }
}

impl Step {
    fn session_id(&self) -> Option<SessionId> {
        match self {
            Step::Save(session) | Step::Remove(session) => Some(session.id.clone()),
            _ => None,
        }
    }
}
