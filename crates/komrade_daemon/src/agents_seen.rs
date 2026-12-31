//! What the agents of the sessions on this machine do.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use komrade_agent_status::{
    AgentReport, AgentRun, AgentStanding, AgentStatusChange, Conversation, Moment,
};
use komrade_agents::{
    AgentCli, AgentEvent, AgentState, BlockedOn, ConversationId, Speaker, WantsToRun,
};
use komrade_kernel::{SessionAddress, SessionId};
use komrade_machine::agent_files::{self, AgentFiles};
use komrade_machine::{Client, Context};
use komrade_session::{AgentIs, Session, SessionStoreError, TerminalState};
use komrade_sessions_api as api;
use komrade_sessions_server::{AgentRuns, AskedAt, RestingAgent, Rests, WaitsForMe, WaitsSince};

/// What was heard of the agent of each session, held in memory. What the hooks left on disk fills in what this daemon
/// did not hear, as before it ran.
#[derive(Default)]
pub(crate) struct AgentsSeen {
    /// `None` when nothing is left anywhere, as in a test.
    files: Option<AgentFiles>,
    known: Mutex<BTreeMap<SessionId, AgentStanding>>,
    /// The conversation that is kept with each session, as far as this daemon saw it there.
    kept: Mutex<BTreeMap<SessionId, Conversation>>,
    /// What changed and was not [told](Self::tell_changes) yet, in the order in which it was heard.
    changes: Mutex<VecDeque<(SessionId, AgentStatusChange)>>,
    /// Whether somebody began to wait for me, or waits no more, since that was [asked](Self::other_ones_wait) last.
    other_ones_wait: AtomicBool,
    /// Held while changes are told, so that they keep that order.
    telling: tokio::sync::Mutex<()>,
}

/// Who of an agent waits for me, or that it does nothing.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct OfAgent {
    pub(crate) waiting: Vec<WaitsForMe>,
    pub(crate) resting: Option<RestingAgent>,
}

/// What the hooks of an agent left cannot be read, and this daemon heard nothing of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NotRead;

impl AgentsSeen {
    /// Reads what the hooks left in `files` before, of which nothing is a change. It waits for the disk.
    pub(crate) fn over(files: AgentFiles) -> Self {
        let before = files.sessions().unwrap_or_else(|error| {
            tracing::warn!(%error, "what the agents did before this daemon started is not known");
            Vec::new()
        });
        let seen = Self {
            files: Some(files),
            ..Self::default()
        };
        for session in before {
            seen.standing(&session, agent_files::now());
        }
        seen.changes().clear();
        seen.other_ones_wait();
        seen
    }

    /// Has `client` tell what the agents became and nobody was told yet. What could not be told waits for the next call.
    pub(crate) async fn tell_changes<C: Context>(
        &self,
        client: &Client<C>,
    ) -> Result<(), SessionStoreError> {
        let _telling = self.telling.lock().await;
        loop {
            let next = self.changes().front().cloned();
            let Some((session, change)) = next else {
                return Ok(());
            };
            client.tell_status_change(&session, change).await?;
            self.changes().pop_front();
        }
    }

    /// Whether others wait for me than when this was asked last, as far as was heard or read. Each agent of which something
    /// is learned counts, whoever asked about it: what one has read is no news to the next.
    pub(crate) fn other_ones_wait(&self) -> bool {
        self.other_ones_wait.swap(false, Ordering::Relaxed)
    }

    /// `after` is known of the agent of `session` at `now`, of which `before` was.
    fn heard(
        &self,
        session: &SessionId,
        before: Option<&AgentStanding>,
        after: &AgentStanding,
        now: Moment,
    ) {
        let waited = before.map(AgentStanding::waiting).unwrap_or_default();
        if after.waiting() != waited {
            self.other_ones_wait.store(true, Ordering::Relaxed);
        }
        let changes = after.changes_since(before, now);
        let of_session = changes.into_iter().map(|it| (session.clone(), it));
        self.changes().extend(of_session);
    }

    /// Takes what happened to the agent of `session`, and says whether it does something else now. It waits for the disk.
    pub(crate) fn take(&self, session: SessionId, report: AgentReport) -> api::Reported {
        let mut known = self.known();
        let left = self.left(&session);
        let held = known.get(&session).cloned();
        let before = held.as_ref().and_then(AgentStanding::status);
        let moment = report.moment;
        let known_now = AgentStanding::later(held.clone(), left);
        let Some(after) = AgentStanding::after(known_now, report) else {
            return api::Reported::Unchanged;
        };
        // The hook left it on disk first, so what was held says what it was before.
        self.heard(&session, held.as_ref(), &after, moment);
        let status = after.status();
        known.insert(session, after);
        if status == before {
            api::Reported::Unchanged
        } else {
            api::Reported::Changed
        }
    }

    /// Takes that I look at `session` at `now`. It waits for the disk.
    pub(crate) fn look(&self, session: &SessionId, now: Moment) {
        let mut known = self.known();
        // It is read before that I looked is left there too: what the agent finished just now is still a change.
        let left = self.left(session);
        if let Some(files) = &self.files
            && let Err(error) = files.look(session, now)
        {
            tracing::warn!(%error, "that I looked at a session is forgotten with this daemon");
        }
        let held = known.remove(session);
        if let Some(mut standing) = AgentStanding::later(held.clone(), left) {
            self.heard(session, held.as_ref(), &standing, now);
            standing.look(now);
            known.insert(session.clone(), standing);
        }
    }

    /// The conversation that the agent of `session` named last, as far as this daemon heard or read.
    pub(crate) fn conversation(&self, session: &SessionId) -> Option<Conversation> {
        self.known().get(session)?.conversation.clone()
    }

    /// The same, when it is not known to be kept with `session`.
    pub(crate) fn unkept(&self, session: &SessionId) -> Option<Conversation> {
        let last = self.conversation(session)?;
        (self.kept_ones().get(session) != Some(&last)).then_some(last)
    }

    /// `conversation` is kept with `session` now.
    pub(crate) fn kept(&self, session: SessionId, conversation: Conversation) {
        self.kept_ones().insert(session, conversation);
    }

    /// What the agent of each of `sessions` does at `now`, and its last conversation. Returns those with which another
    /// conversation is kept, or none. It waits for the disk.
    ///
    /// They are all there are, next to those that are `not_read`: these did not end, so what is known of their agents
    /// stays. What is known of any other is forgotten.
    pub(crate) fn of_all(
        &self,
        sessions: &mut [api::Session],
        not_read: &BTreeSet<SessionId>,
        now: Moment,
    ) -> Vec<SessionId> {
        let read = sessions.iter().map(|it| &it.id);
        let ids: BTreeSet<SessionId> = read.chain(not_read).cloned().collect();
        if let Some(files) = &self.files
            && let Err(error) = files.keep_only(&ids)
        {
            tracing::warn!(%error, "what the agent of a session that ended left behind stays");
        }
        let mut unkept = Vec::new();
        for session in sessions {
            session.agent = self.of(&session.id, now);
            let Some(last) = self.conversation(&session.id) else {
                continue;
            };
            let told = conversation_to(&last);
            if session.conversation.as_ref() == Some(&told) {
                self.kept(session.id.clone(), last);
            } else {
                session.conversation = Some(told);
                unkept.push(session.id.clone());
            }
        }
        self.known().retain(|id, standing| {
            let is_there = ids.contains(id);
            if !is_there && !standing.waiting().is_empty() {
                self.other_ones_wait.store(true, Ordering::Relaxed);
            }
            is_there
        });
        self.kept_ones().retain(|id, _| ids.contains(id));
        unkept
    }

    fn of(&self, session: &SessionId, now: Moment) -> Option<api::Agent> {
        let standing = self.standing(session, now)?;
        standing.status().map(|status| api::Agent {
            cli: cli_to(standing.cli),
            status: state_to(status.state),
            since: status.since,
        })
    }

    /// Whether `process` is the agent of `session` that `run` started, at `now`. It waits for the disk.
    pub(crate) fn is_agent(
        &self,
        session: &SessionId,
        run: &AgentRun,
        process: u32,
        now: Moment,
    ) -> bool {
        let standing = self.standing(session, now);
        standing.is_some_and(|it| it.is_process(run, process))
    }

    /// Whether `process` is the agent of `session` that `run` started, and does nothing at `now`. It waits for the disk.
    pub(crate) fn rests(
        &self,
        session: &SessionId,
        run: &AgentRun,
        process: u32,
        conversation: &str,
        now: Moment,
    ) -> Rests {
        match self.standing(session, now) {
            Some(standing) if standing.is_process(run, process) => {
                match standing.rests(conversation) {
                    true => Rests::Yes,
                    false => Rests::No,
                }
            }
            _ => Rests::ForAnother,
        }
    }

    /// Whether an agent that komrade started runs in `session`, whatever it said until now. It waits for the disk.
    pub(crate) fn runs(&self, session: &SessionId) -> AgentRuns {
        let Some(files) = &self.files else {
            return AgentRuns::NotKnown {
                reason: "this daemon has no files of agents".to_owned(),
            };
        };
        match files.is_running(session) {
            Ok(true) => AgentRuns::Yes,
            Ok(false) => AgentRuns::No,
            Err(error) => AgentRuns::NotKnown {
                reason: error.to_string(),
            },
        }
    }

    /// Whether the agent of `session` runs at `now`, and is one of these processes. It waits for the disk.
    pub(crate) fn is_one_of(
        &self,
        session: &SessionId,
        processes: &BTreeSet<u32>,
        now: Moment,
    ) -> bool {
        let standing = self.standing(session, now);
        let running = standing.filter(|it| it.ended.is_none());
        let process = running.and_then(|it| it.process);
        process.is_some_and(|process| processes.contains(&process))
    }

    /// Whether whoever asked something then still waits for me, at `now`. It waits for the disk.
    pub(crate) fn waits_since(&self, asked: &AskedAt, now: Moment) -> WaitsSince {
        let Some(standing) = self.standing(&asked.session, now) else {
            return WaitsSince::NotKnown;
        };
        let run = AgentRun::new(asked.run.as_str());
        let helper = asked.helper.as_deref();
        match standing.waits_since(&run, asked.process, helper, asked.order) {
            komrade_agent_status::WaitsSince::Waits => WaitsSince::Waits,
            komrade_agent_status::WaitsSince::WentOn => WaitsSince::WentOn,
            komrade_agent_status::WaitsSince::Interrupted => WaitsSince::Interrupted,
            komrade_agent_status::WaitsSince::Gone => WaitsSince::Gone,
            komrade_agent_status::WaitsSince::NotKnown => WaitsSince::NotKnown,
        }
    }

    /// Who of the agent of `session`, which is called `address`, waits for me at `now`, or that it rests. It waits for the
    /// disk.
    pub(crate) fn waiting(
        &self,
        session: &SessionId,
        address: Option<&SessionAddress>,
        now: Moment,
    ) -> Result<OfAgent, NotRead> {
        let Some(standing) = self.standing(session, now) else {
            let files = self.files.as_ref();
            return match files.is_some_and(|files| files.read(session).is_err()) {
                true => Err(NotRead),
                false => Ok(OfAgent::default()),
            };
        };
        let waiting = standing.waiting().into_iter();
        let waiting = waiting.map(|waits| WaitsForMe {
            session: session.clone(),
            address: address.cloned(),
            helper: waits.helper.map(str::to_owned),
            on: waits.on.map(on_to),
            wants: waits.wants.map(|it| api::WantsToRun::new(it.as_str())),
            since: waits.since,
        });
        Ok(OfAgent {
            waiting: waiting.collect(),
            resting: address.and_then(|address| resting(session, address, &standing)),
        })
    }

    /// Whether an agent works in `session` at `now`. It waits for the disk.
    pub(crate) fn works(&self, session: &SessionId, now: Moment) -> bool {
        let standing = self.standing(session, now);
        standing.is_some_and(|it| it.works())
    }

    /// Whether an agent works in `session`, whose terminal is in `state`, at `now`. It waits for the disk.
    pub(crate) fn agent_is(&self, session: &Session, state: TerminalState, now: Moment) -> AgentIs {
        AgentIs::of(session, state, self.standing(&session.id, now).as_ref())
    }

    /// All that is known of the agent of `session` at `now`. It waits for the disk.
    fn standing(&self, session: &SessionId, now: Moment) -> Option<AgentStanding> {
        let mut known = self.known();
        let held = known.remove(session);
        let mut standing = AgentStanding::later(held.clone(), self.left(session))?;
        // Whoever says that an agent started holds it as running by then, so this is asked last.
        if !self.is_running(session) {
            if standing.ended.is_none() {
                tracing::warn!(%session, "an agent is gone, and nothing is left that says when it exited");
            }
            standing.end(now);
        }
        self.heard(session, held.as_ref(), &standing, now);
        known.insert(session.clone(), standing.clone());
        Some(standing)
    }

    fn left(&self, session: &SessionId) -> Option<AgentStanding> {
        let read = self.files.as_ref()?.read(session);
        read.unwrap_or_else(|error| {
            tracing::warn!(%error, "what the hooks of an agent left is not known");
            None
        })
    }

    /// Whether the agent of `session` runs. It counts as running when that cannot be told: what it said last stands.
    fn is_running(&self, session: &SessionId) -> bool {
        let Some(files) = &self.files else {
            return true;
        };
        files.is_running(session).unwrap_or_else(|error| {
            tracing::warn!(%error, "whether an agent runs is not known");
            true
        })
    }

    fn kept_ones(&self) -> MutexGuard<'_, BTreeMap<SessionId, Conversation>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn changes(&self) -> MutexGuard<'_, VecDeque<(SessionId, AgentStatusChange)>> {
        self.changes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self) -> MutexGuard<'_, BTreeMap<SessionId, AgentStanding>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `None` for an agent CLI that this daemon does not know.
pub(crate) fn report_from(report: api::ReportAgent) -> Option<(SessionId, AgentReport)> {
    let taken = AgentReport {
        cli: cli_from(report.cli)?,
        run: AgentRun::new(report.run),
        process: report.process,
        moment: Moment {
            at: report.at,
            order: report.order,
        },
        // Whatever is no ID of one is left out, and the rest still counts.
        conversation: report
            .conversation
            .and_then(|id| ConversationId::new(&id).ok()),
        wants: report.wants.map(|it| WantsToRun::new(it.as_str())),
        event: match report.event {
            api::AgentEvent::Started => AgentEvent::Started,
            api::AgentEvent::Became { status, who } => AgentEvent::Became {
                state: state_from(status),
                who: match who {
                    api::Speaker::Agent => Speaker::Agent,
                    api::Speaker::AgentAlone => Speaker::AgentAlone,
                    api::Speaker::Helper(id) => Speaker::Helper { id },
                },
            },
            api::AgentEvent::Opened => AgentEvent::Opened,
            api::AgentEvent::Waits { on } => AgentEvent::Waits { on: on_from(on) },
            api::AgentEvent::Ended => AgentEvent::Ended,
        },
    };
    Some((report.session, taken))
}

/// `None` for one that this daemon does not know.
pub(crate) fn cli_from(cli: api::AgentCli) -> Option<AgentCli> {
    match cli {
        api::AgentCli::Claude => Some(AgentCli::Claude),
        api::AgentCli::Unknown => None,
    }
}

pub(crate) fn conversation_to(conversation: &Conversation) -> api::Conversation {
    api::Conversation {
        cli: cli_to(conversation.cli),
        id: conversation.id.as_str().to_owned(),
    }
}

fn cli_to(cli: AgentCli) -> api::AgentCli {
    match cli {
        AgentCli::Claude => api::AgentCli::Claude,
    }
}

fn state_to(state: AgentState) -> api::AgentState {
    match state {
        AgentState::Idle => api::AgentState::Idle,
        AgentState::Working => api::AgentState::Working,
        AgentState::Done => api::AgentState::Done,
        AgentState::Blocked { on } => api::AgentState::Blocked { on: on.map(on_to) },
        AgentState::Error => api::AgentState::Error,
    }
}

fn state_from(state: api::AgentState) -> AgentState {
    match state {
        api::AgentState::Idle => AgentState::Idle,
        api::AgentState::Working => AgentState::Working,
        api::AgentState::Done => AgentState::Done,
        api::AgentState::Blocked { on } => AgentState::Blocked {
            on: on.map(on_from),
        },
        api::AgentState::Error => AgentState::Error,
    }
}

fn on_to(on: BlockedOn) -> api::BlockedOn {
    match on {
        BlockedOn::Permission => api::BlockedOn::Permission,
        BlockedOn::Question => api::BlockedOn::Question,
        BlockedOn::Auth => api::BlockedOn::Auth,
    }
}

fn on_from(on: api::BlockedOn) -> BlockedOn {
    match on {
        api::BlockedOn::Permission => BlockedOn::Permission,
        api::BlockedOn::Question => BlockedOn::Question,
        api::BlockedOn::Auth => BlockedOn::Auth,
    }
}

fn resting(
    session: &SessionId,
    address: &SessionAddress,
    standing: &AgentStanding,
) -> Option<RestingAgent> {
    let conversation = standing.conversation.as_ref()?.id.as_str();
    standing.rests(conversation).then_some(())?;
    Some(RestingAgent {
        session: session.clone(),
        address: address.clone(),
        run: standing.run.as_str().to_owned(),
        process: standing.process?,
        conversation: conversation.to_owned(),
        since: standing.status()?.since,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use komrade_session::{MemorySessionStore, Place, SessionName, SessionStore, SessionsEvent};

    use super::*;
    use crate::sessions::tests::Sessions;

    fn id() -> SessionId {
        SessionId::from("a1b2c3d4")
    }

    fn at(second: u32) -> Moment {
        Moment {
            at: chrono::DateTime::from_timestamp(second.into(), 0).unwrap(),
            order: second.into(),
        }
    }

    fn report(second: u32, event: AgentEvent) -> AgentReport {
        AgentReport {
            cli: AgentCli::Claude,
            run: AgentRun::new("one"),
            process: None,
            moment: at(second),
            conversation: None,
            wants: None,
            event,
        }
    }

    fn own(state: AgentState) -> AgentEvent {
        let who = Speaker::Agent;
        AgentEvent::Became { state, who }
    }

    fn state(agents: &AgentsSeen, now: u32) -> Option<api::AgentState> {
        Some(agents.of(&id(), at(now))?.status)
    }

    #[test]
    fn a_report_is_news_when_the_agent_does_something_else_after_it() {
        let agents = AgentsSeen::default();
        let working = || own(AgentState::Working);

        for (second, event, reported) in [
            (1, AgentEvent::Started, api::Reported::Unchanged),
            (2, working(), api::Reported::Changed),
            (3, working(), api::Reported::Unchanged),
            (4, own(AgentState::Done), api::Reported::Changed),
            (3, working(), api::Reported::Unchanged),
        ] {
            assert_eq!(agents.take(id(), report(second, event)), reported);
        }
        assert_eq!(state(&agents, 5), Some(api::AgentState::Done));
    }

    #[test]
    fn whoever_begins_to_wait_or_waits_no_more_is_news_once_and_other_work_is_not() {
        let agents = AgentsSeen::default();
        let blocked = |on| AgentState::Blocked { on: Some(on) };
        let helper = |state| AgentEvent::Became {
            state,
            who: Speaker::Helper {
                id: "a7".to_owned(),
            },
        };
        let prompt = AgentEvent::Waits {
            on: BlockedOn::Permission,
        };

        for (second, event, is_news) in [
            (1, AgentEvent::Started, false),
            (2, own(AgentState::Working), false),
            (3, own(blocked(BlockedOn::Question)), true),
            // Its status stays that it is blocked.
            (4, helper(blocked(BlockedOn::Question)), true),
            (5, helper(AgentState::Done), true),
            (6, own(AgentState::Working), true),
            // It may be granted at once.
            (7, own(blocked(BlockedOn::Permission)), false),
            (13, prompt, true),
            (20, own(AgentState::Working), true),
            (21, own(AgentState::Done), false),
        ] {
            agents.take(id(), report(second, event));
            assert_eq!(agents.other_ones_wait(), is_news, "at {second}");
            assert!(!agents.other_ones_wait());
        }
    }

    #[test]
    fn a_daemon_that_starts_again_knows_what_the_hooks_left() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let _runs = files.run(&id()).unwrap();
        files.take(&id(), report(1, AgentEvent::Started)).unwrap();
        let working = report(2, own(AgentState::Working));
        files.take(&id(), working).unwrap();
        let agents = AgentsSeen::over(files.clone());

        assert_eq!(state(&agents, 3), Some(api::AgentState::Working));

        // It hears more than was left.
        agents.take(id(), report(4, own(AgentState::Done)));
        assert_eq!(state(&agents, 5), Some(api::AgentState::Done));
        // It did not hear the last hook.
        let next = report(6, own(AgentState::Working));
        files.take(&id(), next).unwrap();
        assert_eq!(state(&agents, 7), Some(api::AgentState::Working));
    }

    #[test]
    fn what_i_looked_at_is_no_news_to_the_next_daemon_either() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let _runs = files.run(&id()).unwrap();
        files.take(&id(), report(1, AgentEvent::Started)).unwrap();
        let done = report(2, own(AgentState::Done));
        files.take(&id(), done).unwrap();
        let agents = AgentsSeen::over(files.clone());
        assert_eq!(state(&agents, 3), Some(api::AgentState::Done));

        agents.look(&id(), at(4));

        assert_eq!(state(&agents, 5), Some(api::AgentState::Idle));
        let next = AgentsSeen::over(files);
        assert_eq!(state(&next, 6), Some(api::AgentState::Idle));
    }

    #[test]
    fn an_agent_that_rested_before_this_daemon_started_is_known_to_rest() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let _runs = files.run(&id()).unwrap();
        files.take(&id(), report(1, AgentEvent::Started)).unwrap();
        let conversation = Some(ConversationId::new("7c41e0b2").unwrap());
        let done = AgentReport {
            process: Some(std::process::id()),
            conversation,
            ..report(2, own(AgentState::Done))
        };
        files.take(&id(), done).unwrap();
        let agents = AgentsSeen::over(files);
        let address = "claude@kp/main".parse().unwrap();

        let of_it = |address| agents.waiting(&id(), address, at(3)).ok().unwrap();

        let resting = of_it(Some(&address)).resting.unwrap();
        assert_eq!(resting.conversation, "7c41e0b2");
        assert_eq!(resting.since, at(2).at);
        assert_eq!(of_it(None).resting, None, "it has no mail");
    }

    #[test]
    fn whether_an_agent_runs_goes_by_its_process_and_is_not_known_without_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let agents = AgentsSeen::over(files.clone());
        assert_eq!(agents.runs(&id()), AgentRuns::No);

        let runs = files.run(&id()).unwrap();
        assert_eq!(agents.runs(&id()), AgentRuns::Yes, "it did nothing yet");
        drop(runs);
        assert_eq!(agents.runs(&id()), AgentRuns::No);

        let not_known = AgentsSeen::default().runs(&id());
        assert!(matches!(not_known, AgentRuns::NotKnown { .. }));
    }

    #[test]
    fn an_agent_whose_process_is_gone_does_nothing_also_after_the_next_look() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let runs = files.run(&id()).unwrap();
        files.take(&id(), report(1, AgentEvent::Started)).unwrap();
        let working = report(2, own(AgentState::Working));
        files.take(&id(), working).unwrap();
        let agents = AgentsSeen::over(files.clone());
        assert!(state(&agents, 3).is_some());

        drop(runs);
        assert_eq!(state(&agents, 4), None);
        // Another one starts, and did not say anything yet.
        let _runs = files.run(&id()).unwrap();
        assert_eq!(state(&agents, 5), None);
    }

    /// What the agent became in each change that was not told yet, and forgets them.
    fn became(agents: &AgentsSeen) -> Vec<Option<AgentState>> {
        let changes = std::mem::take(&mut *agents.changes());
        changes.into_iter().map(|(_, change)| change.to).collect()
    }

    #[test]
    fn what_an_agent_did_before_the_start_is_no_change_and_what_it_does_since_is_one() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let _runs = files.run(&id()).unwrap();
        files.take(&id(), report(1, AgentEvent::Started)).unwrap();
        let blocked = AgentState::Blocked {
            on: Some(BlockedOn::Permission),
        };
        files.take(&id(), report(2, own(blocked))).unwrap();
        let agents = AgentsSeen::over(files.clone());

        state(&agents, 3);
        agents.take(id(), report(2, own(blocked)));
        assert_eq!(became(&agents), []);

        // The hook leaves it on disk, and somebody looks at the list before the daemon is told.
        let done = || report(4, own(AgentState::Done));
        files.take(&id(), done()).unwrap();
        state(&agents, 5);
        agents.take(id(), done());
        state(&agents, 6);
        assert_eq!(became(&agents), [Some(AgentState::Done)]);
    }

    #[test]
    fn a_permission_that_was_asked_for_before_the_start_is_a_change_once_a_prompt_waits() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let _runs = files.run(&id()).unwrap();
        let permission = Some(BlockedOn::Permission);
        let blocked = AgentState::Blocked { on: permission };
        for (second, event) in [
            (1, AgentEvent::Started),
            (2, own(AgentState::Working)),
            (3, own(blocked)),
        ] {
            files.take(&id(), report(second, event)).unwrap();
        }
        let agents = AgentsSeen::over(files.clone());
        assert_eq!(became(&agents), []);

        let waits = || {
            let on = BlockedOn::Permission;
            report(9, AgentEvent::Waits { on })
        };
        files.take(&id(), waits()).unwrap();
        // The daemon hears of it from the disk, before it is told.
        state(&agents, 10);
        agents.take(id(), waits());
        assert_eq!(became(&agents), [Some(blocked)]);

        let next = AgentsSeen::over(files);
        next.take(id(), waits());
        assert_eq!(became(&next), [], "the daemon before said it");
    }

    #[test]
    fn the_command_that_waits_for_me_outlives_the_daemon_and_is_gone_when_its_agent_goes_on() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let _runs = files.run(&id()).unwrap();
        let permission = Some(BlockedOn::Permission);
        let asks = AgentReport {
            wants: Some(WantsToRun::new("git push")),
            ..report(2, own(AgentState::Blocked { on: permission }))
        };
        let on = BlockedOn::Permission;
        for report in [
            report(1, AgentEvent::Started),
            asks,
            report(8, AgentEvent::Waits { on }),
        ] {
            files.take(&id(), report).unwrap();
        }
        let agents = AgentsSeen::over(files.clone());
        let wants = |second| {
            let waiting = agents.waiting(&id(), None, at(second)).unwrap();
            let wants = waiting.waiting.into_iter().map(|it| it.wants);
            wants.collect::<Vec<_>>()
        };
        assert_eq!(wants(9), [Some(api::WantsToRun::new("git push"))]);

        agents.take(id(), report(10, own(AgentState::Working)));
        assert_eq!(wants(11), []);
    }

    #[test]
    fn that_i_look_is_no_change_and_hides_none() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let agents = AgentsSeen::over(files.clone());
        let runs = files.run(&id()).unwrap();
        files.take(&id(), report(1, AgentEvent::Started)).unwrap();
        let done = || report(2, own(AgentState::Done));
        files.take(&id(), done()).unwrap();

        // I looked before the daemon was told.
        agents.look(&id(), at(3));
        agents.take(id(), done());
        assert_eq!(became(&agents), [Some(AgentState::Done)]);

        // Nobody says that it exited.
        drop(runs);
        state(&agents, 4);
        state(&agents, 5);
        assert_eq!(became(&agents), [None]);
    }

    #[test]
    fn an_agent_that_was_done_and_exited_while_no_daemon_ran_is_no_change_of_this_one() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        files.take(&id(), report(1, AgentEvent::Started)).unwrap();
        let done = report(2, own(AgentState::Done));
        files.take(&id(), done).unwrap();

        let agents = AgentsSeen::over(files);

        assert_eq!(state(&agents, 3), Some(api::AgentState::Done));
        assert_eq!(became(&agents), []);
    }

    /// A store of records that can be made to fail, and lets others go first with each read.
    struct Failing {
        records: MemorySessionStore,
        fails: Arc<AtomicBool>,
    }

    impl SessionStore for Failing {
        async fn load(&self) -> Result<Vec<Session>, SessionStoreError> {
            tokio::task::yield_now().await;
            if self.fails.load(Ordering::Relaxed) {
                return Err(SessionStoreError {
                    reason: "the disk is away".into(),
                });
            }
            self.records.load().await
        }

        async fn ids(&self) -> Result<BTreeSet<SessionId>, SessionStoreError> {
            self.records.ids().await
        }

        async fn save(&self, session: &Session) -> Result<(), SessionStoreError> {
            self.records.save(session).await
        }

        async fn save_place(
            &self,
            id: &SessionId,
            place: &Place,
            renamed: Option<&SessionName>,
        ) -> Result<(), SessionStoreError> {
            self.records.save_place(id, place, renamed).await
        }

        async fn remove(&self, id: &SessionId) -> Result<(), SessionStoreError> {
            self.records.remove(id).await
        }
    }

    fn kept(id: &str) -> Session {
        Session::builder()
            .id(id)
            .path("/work/notes")
            .branch("notes")
            .created_at(at(0).at)
            .build()
    }

    #[tokio::test]
    async fn each_change_is_told_once_in_order_and_waits_while_the_records_cannot_be_read() {
        let fails = Arc::new(AtomicBool::new(true));
        let records = Failing {
            records: MemorySessionStore::with([kept("one"), kept("two")]),
            fails: Arc::clone(&fails),
        };
        let (told, mut events) = tokio::sync::mpsc::unbounded_channel();
        let client = Client::new(Sessions {
            told: Some(told),
            ..Sessions::kept_in(records)
        });
        let agents = AgentsSeen::default();
        // The record of the second one is gone, and holds up nothing.
        for session in ["one", "ended", "two"] {
            agents.take(session.into(), report(1, AgentEvent::Started));
            agents.take(session.into(), report(2, own(AgentState::Done)));
        }
        let blocked = AgentState::Blocked { on: None };
        agents.take("one".into(), report(3, own(blocked)));

        assert!(agents.tell_changes(&client).await.is_err());
        assert!(events.try_recv().is_err());

        fails.store(false, Ordering::Relaxed);
        let (one, other) = tokio::join!(agents.tell_changes(&client), agents.tell_changes(&client));

        assert_eq!((one, other), (Ok(()), Ok(())));
        let mut said = Vec::new();
        while let Ok(event) = events.try_recv() {
            let SessionsEvent::SessionStatusChanged {
                session, change, ..
            } = event
            else {
                panic!("{event:?}");
            };
            said.push((session.id.to_string(), change.to));
        }
        let expected = [
            ("one".to_owned(), Some(AgentState::Done)),
            ("two".to_owned(), Some(AgentState::Done)),
            ("one".to_owned(), Some(blocked)),
        ];
        assert_eq!(said, expected);
    }

    #[test]
    fn the_agent_is_the_first_process_that_spoke_for_its_start_while_it_runs() {
        let agents = AgentsSeen::default();
        let run = AgentRun::new("one");
        let said_by = |second, process| AgentReport {
            process: Some(process),
            ..report(second, own(AgentState::Working))
        };
        let is_agent = |run: &AgentRun, process| agents.is_agent(&id(), run, process, at(9));

        agents.take(id(), report(1, AgentEvent::Started));
        assert!(!is_agent(&run, 100), "nobody spoke yet");
        agents.take(id(), said_by(2, 100));
        agents.take(id(), said_by(3, 200));

        assert!(is_agent(&run, 100));
        assert!(!is_agent(&run, 200), "it is one that the agent runs");
        assert!(agents.is_one_of(&id(), &[1, 100, 300].into(), at(9)));
        assert!(!agents.is_one_of(&id(), &[1, 300].into(), at(9)));
        assert!(!is_agent(&AgentRun::new("two"), 100));
        agents.take(id(), report(4, AgentEvent::Ended));
        assert!(!is_agent(&run, 100));
        assert!(!agents.is_one_of(&id(), &[100].into(), at(9)));
    }

    #[test]
    fn a_session_that_nobody_reported_of_has_no_agent_and_one_that_is_gone_is_forgotten() {
        let agents = AgentsSeen::default();
        assert_eq!(state(&agents, 1), None);

        agents.take(id(), report(1, AgentEvent::Started));
        agents.take(id(), report(2, own(AgentState::Working)));
        agents.of_all(&mut [], &BTreeSet::new(), at(3));
        assert_eq!(state(&agents, 4), None);
    }
}
