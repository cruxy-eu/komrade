//! What the agent of a session does, from what is reported of it.
//!
//! The hooks of an agent run next to each other, so their reports arrive in any order. Which came later is told by the
//! [`order`](Moment::order) of each, never by the clock on the wall, which may be set back.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use komrade_agents::{AgentCli, AgentEvent, AgentState, BlockedOn, Speaker};

/// When something happened, on one machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// By the clock on the wall, to be shown.
    pub at: DateTime<Utc>,
    /// By a clock that every process of the machine reads and that nobody sets. It begins anew when the machine does.
    pub order: u64,
}

/// One start of an agent, by an ID that no other start has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRun(String);

impl AgentRun {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// That something happened to the agent of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentReport {
    pub cli: AgentCli,
    pub run: AgentRun,
    /// The process of the agent that says it, when it is one that does.
    pub process: Option<u32>,
    pub moment: Moment,
    pub event: AgentEvent,
}

/// What an agent does, and since when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentStatus {
    pub state: AgentState,
    pub since: DateTime<Utc>,
}

/// What is known of a helper of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelperStanding {
    /// The [`order`](Moment::order) of the last thing that it said.
    pub heard: u64,
    /// `None` while it goes on without me.
    pub blocked: Option<HelperBlocked>,
}

/// That a helper cannot go on without me.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelperBlocked {
    pub on: Option<BlockedOn>,
    pub since: DateTime<Utc>,
}

/// All that is known of the agent that was started last in a session.
///
/// Its [status](Self::status) is what the agent itself does, unless a helper of it, which works by itself, waits for me.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentStanding {
    pub cli: AgentCli,
    /// Its start. What another one says is not about it.
    pub run: AgentRun,
    /// The first process that spoke for it. An agent that it runs itself has another one, and is not heard.
    pub process: Option<u32>,
    /// `None` while it did not say.
    pub own: Option<AgentStatus>,
    /// The [`order`](Moment::order) of the last thing that the agent itself said.
    pub heard: u64,
    /// Its helpers, by their ID.
    pub helpers: BTreeMap<String, HelperStanding>,
    /// Until when what a helper said counts no more.
    pub alone: u64,
    /// `None` while it runs.
    pub ended: Option<u64>,
    /// The [`order`](Moment::order) of the last thing of all this.
    pub last: u64,
}

impl AgentStanding {
    /// What is known after `report`, of an agent of which `before` was known. The same report twice changes nothing.
    pub fn after(before: Option<Self>, report: AgentReport) -> Option<Self> {
        let AgentReport {
            cli,
            run,
            process,
            moment,
            event,
        } = report;
        let is_known = before.as_ref().is_some_and(|it| it.run == run);
        if event == AgentEvent::Started && !is_known {
            return Some(Self::started(cli, run, moment.order));
        }
        let mut standing = before?;
        // The last hook of an agent may be overtaken by its exit, and still says what the agent finished.
        let is_late = standing.ended.is_some_and(|end| moment.order > end);
        if !is_known || is_late || !standing.is_said_by(process) {
            return Some(standing);
        }
        match event {
            AgentEvent::Started => return Some(standing),
            AgentEvent::Ended => standing.ended = Some(moment.order),
            AgentEvent::Became { state, who } => match who {
                Speaker::Agent => standing.hear(state, moment),
                Speaker::AgentAlone => {
                    standing.hear(state, moment);
                    standing.leave_helpers(moment.order);
                }
                Speaker::Helper { id } => standing.hear_of_helper(id, state, moment),
            },
        }
        standing.last = standing.last.max(moment.order);
        if standing.ended.is_some() {
            standing.leave_what_it_finished();
        }
        Some(standing)
    }

    /// Of what is known of the agent of one session, `held` or what its hooks `left`, that which knows more. The hooks
    /// leave each start first, so when these are two starts, the one that is not held is the later one.
    pub fn later(held: Option<Self>, left: Option<Self>) -> Option<Self> {
        match (held, left) {
            (Some(held), Some(left)) if held.run == left.run && left.last <= held.last => {
                Some(held)
            }
            (held, None) => held,
            (_, left) => left,
        }
    }

    fn started(cli: AgentCli, run: AgentRun, order: u64) -> Self {
        Self {
            cli,
            run,
            process: None,
            own: None,
            heard: order,
            helpers: BTreeMap::new(),
            alone: order,
            ended: None,
            last: order,
        }
    }

    /// Whether `process` is that of the agent, which is the first that spoke: whatever the agent runs comes later.
    fn is_said_by(&mut self, process: Option<u32>) -> bool {
        match (self.process, process) {
            (Some(own), Some(process)) => own == process,
            (None, Some(_)) => {
                self.process = process;
                true
            }
            (_, None) => true,
        }
    }

    /// It was seen not to run any more at `now`, though nobody said that it exited.
    pub fn end(&mut self, now: Moment) {
        if self.ended.is_none() {
            self.ended = Some(now.order);
            self.last = self.last.max(now.order);
            self.leave_what_it_finished();
        }
    }

    /// I look at its session at `now`, so what it finished is no news any more.
    pub fn look(&mut self, now: Moment) {
        let Some(own) = self.own else { return };
        if matches!(own.state, AgentState::Done | AgentState::Error) {
            let runs = self.ended.is_none();
            self.own = runs.then_some(AgentStatus {
                state: AgentState::Idle,
                since: now.at,
            });
            self.last = self.last.max(now.order);
        }
    }

    fn leave_what_it_finished(&mut self) {
        self.helpers.clear();
        self.own = self
            .own
            .filter(|own| matches!(own.state, AgentState::Done | AgentState::Error));
    }

    fn leave_helpers(&mut self, order: u64) {
        self.alone = self.alone.max(order);
        self.helpers.retain(|_, helper| helper.heard > order);
    }

    fn hear(&mut self, state: AgentState, moment: Moment) {
        if moment.order <= self.heard {
            return;
        }
        self.heard = moment.order;
        if self.own.is_none_or(|own| own.state != state) {
            self.own = Some(AgentStatus {
                state,
                since: moment.at,
            });
        }
    }

    fn hear_of_helper(&mut self, id: String, state: AgentState, moment: Moment) {
        let known = self.helpers.get(&id).copied();
        let heard = known.map_or(self.alone, |known| known.heard);
        if moment.order <= heard {
            return;
        }
        let blocked = match state {
            AgentState::Blocked { on } => {
                let before = known.and_then(|known| known.blocked);
                let before = before.filter(|before| before.on == on);
                Some(before.unwrap_or(HelperBlocked {
                    on,
                    since: moment.at,
                }))
            }
            _ => None,
        };
        let heard = moment.order;
        self.helpers.insert(id, HelperStanding { heard, blocked });
    }

    /// What the agent does, or `None` when it did not say or runs no more.
    pub fn status(&self) -> Option<AgentStatus> {
        let is_blocked = |own: &AgentStatus| matches!(own.state, AgentState::Blocked { .. });
        if self.own.as_ref().is_some_and(is_blocked) {
            return self.own;
        }
        let blocked = self.helpers.values().filter_map(|helper| helper.blocked);
        let first = blocked.min_by_key(|blocked| blocked.since);
        let helper = first.map(|blocked| AgentStatus {
            state: AgentState::Blocked { on: blocked.on },
            since: blocked.since,
        });
        helper.or(self.own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERMISSION: AgentState = AgentState::Blocked {
        on: Some(BlockedOn::Permission),
    };

    fn moment(second: u32) -> Moment {
        Moment {
            at: DateTime::from_timestamp(second.into(), 0).unwrap(),
            order: second.into(),
        }
    }

    fn report(second: u32, event: AgentEvent) -> AgentReport {
        AgentReport {
            cli: AgentCli::Claude,
            run: AgentRun::new("one"),
            process: Some(100),
            moment: moment(second),
            event,
        }
    }

    fn after(events: &[(u32, AgentEvent)]) -> Option<AgentStanding> {
        events.iter().fold(None, |before, (second, event)| {
            AgentStanding::after(before, report(*second, event.clone()))
        })
    }

    fn status(events: &[(u32, AgentEvent)]) -> Option<(AgentState, i64)> {
        status_of(&after(events)?)
    }

    fn status_of(standing: &AgentStanding) -> Option<(AgentState, i64)> {
        let status = standing.status()?;
        Some((status.state, status.since.timestamp()))
    }

    fn own(state: AgentState) -> AgentEvent {
        let who = Speaker::Agent;
        AgentEvent::Became { state, who }
    }

    fn alone(state: AgentState) -> AgentEvent {
        let who = Speaker::AgentAlone;
        AgentEvent::Became { state, who }
    }

    fn of_helper(state: AgentState) -> AgentEvent {
        let id = "a7".to_owned();
        let who = Speaker::Helper { id };
        AgentEvent::Became { state, who }
    }

    #[test]
    fn an_agent_that_did_not_say_what_it_does_has_no_status() {
        assert_eq!(status(&[(1, AgentEvent::Started)]), None);
        assert_eq!(after(&[(1, own(AgentState::Working))]), None);
    }

    #[test]
    fn it_is_in_a_state_since_it_came_to_it() {
        let working = own(AgentState::Working);
        let events = [(1, AgentEvent::Started), (2, working.clone()), (3, working)];

        assert_eq!(status(&events), Some((AgentState::Working, 2)));
    }

    #[test]
    fn a_report_that_was_overtaken_changes_nothing() {
        let events = [
            (1, AgentEvent::Started),
            (5, own(AgentState::Done)),
            (4, own(AgentState::Working)),
        ];
        let of_a_helper = [
            (1, AgentEvent::Started),
            (2, own(AgentState::Working)),
            (4, of_helper(AgentState::Working)),
            (3, of_helper(PERMISSION)),
        ];

        assert_eq!(status(&events), Some((AgentState::Done, 5)));
        assert_eq!(status(&of_a_helper), Some((AgentState::Working, 2)));
    }

    #[test]
    fn a_clock_that_is_set_back_holds_nothing_up() {
        let mut stopped = report(3, own(AgentState::Done));
        stopped.moment.at = DateTime::from_timestamp(-3600, 0).unwrap();
        let standing = after(&[(1, AgentEvent::Started), (2, own(AgentState::Working))]);

        let standing = AgentStanding::after(standing, stopped).unwrap();
        assert_eq!(status_of(&standing), Some((AgentState::Done, -3600)));
    }

    #[test]
    fn what_another_start_said_is_not_about_this_one_whatever_the_order() {
        let first = after(&[(5, AgentEvent::Started), (6, own(AgentState::Working))]);
        let again = AgentReport {
            run: AgentRun::new("two"),
            // The machine started again meanwhile.
            ..report(1, AgentEvent::Started)
        };
        let second = AgentStanding::after(first, again);
        let straggler = report(7, own(AgentState::Done));

        let second = AgentStanding::after(second, straggler).unwrap();
        assert_eq!(second.run, AgentRun::new("two"));
        assert_eq!(second.status(), None);
    }

    #[test]
    fn an_agent_that_the_agent_runs_does_not_speak_for_it() {
        let standing = after(&[(1, AgentEvent::Started), (2, own(AgentState::Working))]);
        let inner = AgentReport {
            process: Some(200),
            ..report(3, alone(AgentState::Done))
        };

        let standing = AgentStanding::after(standing, inner).unwrap();
        assert_eq!(status_of(&standing), Some((AgentState::Working, 2)));
    }

    #[test]
    fn a_helper_that_waits_for_me_counts_until_it_goes_on_itself() {
        let mut events = vec![
            (1, AgentEvent::Started),
            (2, own(AgentState::Working)),
            (3, of_helper(PERMISSION)),
            (4, own(AgentState::Working)),
            (5, own(AgentState::Done)),
        ];
        assert_eq!(status(&events), Some((PERMISSION, 3)));

        events.push((6, of_helper(AgentState::Working)));
        assert_eq!(status(&events), Some((AgentState::Done, 5)));
    }

    #[test]
    fn a_helper_that_vanished_is_forgotten_once_the_agent_is_alone() {
        let blocked = [
            (1, AgentEvent::Started),
            (2, own(AgentState::Working)),
            (3, of_helper(PERMISSION)),
        ];
        for state in [AgentState::Working, AgentState::Done, AgentState::Idle] {
            let mut events = blocked.to_vec();
            events.push((5, alone(state)));
            // It was overtaken.
            events.push((4, of_helper(PERMISSION)));
            assert_eq!(status(&events).unwrap().0, state);

            events.push((6, of_helper(PERMISSION)));
            assert_eq!(status(&events), Some((PERMISSION, 6)));
        }
    }

    #[test]
    fn a_helper_that_works_does_not_answer_for_the_agent() {
        let events = [
            (1, AgentEvent::Started),
            (2, own(PERMISSION)),
            (3, of_helper(AgentState::Working)),
        ];

        assert_eq!(status(&events), Some((PERMISSION, 2)));
    }

    #[test]
    fn what_an_agent_finished_outlives_it_and_what_it_was_doing_does_not() {
        for (state, left) in [
            (AgentState::Done, Some((AgentState::Done, 2))),
            (AgentState::Error, Some((AgentState::Error, 2))),
            (AgentState::Working, None),
            (AgentState::Idle, None),
            (PERMISSION, None),
        ] {
            let events = [
                (1, AgentEvent::Started),
                (2, own(state)),
                (3, of_helper(PERMISSION)),
                (4, AgentEvent::Ended),
                (5, own(AgentState::Done)),
            ];

            assert_eq!(status(&events), left, "{state:?}");
        }
    }

    #[test]
    fn the_last_hook_of_an_agent_is_heard_after_its_exit() {
        let events = [
            (1, AgentEvent::Started),
            (2, own(AgentState::Working)),
            (4, AgentEvent::Ended),
            (3, own(AgentState::Done)),
        ];

        assert_eq!(status(&events), Some((AgentState::Done, 3)));
    }

    #[test]
    fn what_i_looked_at_is_no_news() {
        let seen = |events: &[(u32, AgentEvent)]| {
            let mut standing = after(events).unwrap();
            standing.look(moment(9));
            status_of(&standing)
        };
        for finished in [AgentState::Done, AgentState::Error] {
            let mut events = vec![(1, AgentEvent::Started), (2, own(finished))];
            assert_eq!(seen(&events), Some((AgentState::Idle, 9)));
            events.push((3, AgentEvent::Ended));
            assert_eq!(seen(&events), None);
        }
        let blocked = [(1, AgentEvent::Started), (2, own(PERMISSION))];
        assert_eq!(seen(&blocked), Some((PERMISSION, 2)));
    }

    #[test]
    fn the_same_reports_again_change_nothing() {
        let mut events = vec![
            (1, AgentEvent::Started),
            (2, own(AgentState::Working)),
            (3, of_helper(PERMISSION)),
        ];
        let once = after(&events);

        events.extend(events.clone());
        assert_eq!(after(&events), once);
    }

    #[test]
    fn what_knows_more_counts_and_what_is_held_when_both_know_as_much() {
        let earlier = after(&[(1, AgentEvent::Started)]);
        let later = after(&[(1, AgentEvent::Started), (2, own(AgentState::Working))]);
        let mut ended = later.clone();
        ended.as_mut().unwrap().end(moment(2));
        let mut other = earlier.clone();
        other.as_mut().unwrap().run = AgentRun::new("two");

        for (held, left, counts) in [
            (&earlier, &later, &later),
            (&later, &earlier, &later),
            (&ended, &later, &ended),
            (&later, &other, &other),
            (&None, &later, &later),
            (&later, &None, &later),
        ] {
            assert_eq!(AgentStanding::later(held.clone(), left.clone()), *counts);
        }
        assert_eq!(ended.unwrap().status(), None);
    }
}
