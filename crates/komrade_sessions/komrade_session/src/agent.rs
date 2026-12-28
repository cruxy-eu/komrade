//! What the agent of a session does, from what is reported of it.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use komrade_agents::{AgentCli, AgentEvent, AgentState, BlockedOn};

/// That something happened to the agent of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentReport {
    pub cli: AgentCli,
    /// When it happened. Reports arrive in any order, because the hooks of an agent run next to each other.
    pub at: DateTime<Utc>,
    pub event: AgentEvent,
}

/// What an agent does, and since when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentStatus {
    pub state: AgentState,
    pub since: DateTime<Utc>,
}

/// A helper of an agent that cannot go on without me.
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
    /// When it was started. What happened before was about another one.
    pub started_at: DateTime<Utc>,
    /// `None` while it did not say.
    pub own: Option<AgentStatus>,
    /// When the agent itself last said something.
    pub heard_at: DateTime<Utc>,
    /// The helpers that wait for me, by their ID.
    pub blocked: BTreeMap<String, HelperBlocked>,
    /// `None` while it runs.
    pub ended_at: Option<DateTime<Utc>>,
    /// When the last thing of all this happened.
    pub last_at: DateTime<Utc>,
}

impl AgentStanding {
    /// What is known after `report`, of an agent of which `before` was known. The same report twice changes nothing.
    pub fn after(before: Option<Self>, report: AgentReport) -> Option<Self> {
        let AgentReport { cli, at, event } = report;
        if event == AgentEvent::Started {
            let is_known = before.as_ref().is_some_and(|it| at <= it.started_at);
            return if is_known {
                before
            } else {
                Some(Self::started(cli, at))
            };
        }
        let mut standing = before?;
        // The last hook of an agent may be overtaken by its exit, and still says what the agent finished.
        let is_of_it = at >= standing.started_at && standing.ended_at.is_none_or(|end| at <= end);
        if !is_of_it {
            return Some(standing);
        }
        match event {
            AgentEvent::Started => {}
            AgentEvent::Ended => standing.ended_at = Some(at),
            AgentEvent::Became {
                state,
                helper: Some(helper),
            } => standing.hear_of_helper(helper, state, at),
            AgentEvent::Became {
                state,
                helper: None,
            } => standing.hear(state, at),
        }
        standing.last_at = standing.last_at.max(at);
        if standing.ended_at.is_some() {
            standing.leave_what_it_finished();
        }
        Some(standing)
    }

    /// Of what is known of the agent of one session from two sources, that in which the last thing happened later, and
    /// `held` when it is the same moment.
    pub fn later(held: Option<Self>, other: Option<Self>) -> Option<Self> {
        match (held, other) {
            (Some(held), Some(other)) if other.last_at > held.last_at => Some(other),
            (None, other) => other,
            (held, _) => held,
        }
    }

    fn started(cli: AgentCli, at: DateTime<Utc>) -> Self {
        Self {
            cli,
            started_at: at,
            own: None,
            heard_at: at,
            blocked: BTreeMap::new(),
            ended_at: None,
            last_at: at,
        }
    }

    /// It was seen not to run any more at `now`, though nobody said that it exited.
    pub fn end(&mut self, now: DateTime<Utc>) {
        if self.ended_at.is_none() {
            self.ended_at = Some(now);
            self.last_at = self.last_at.max(now);
            self.leave_what_it_finished();
        }
    }

    fn leave_what_it_finished(&mut self) {
        self.blocked.clear();
        self.own = self
            .own
            .filter(|own| matches!(own.state, AgentState::Done | AgentState::Error));
    }

    fn hear(&mut self, state: AgentState, at: DateTime<Utc>) {
        if at < self.heard_at {
            return;
        }
        self.heard_at = at;
        if self.own.is_none_or(|own| own.state != state) {
            self.own = Some(AgentStatus { state, since: at });
        }
        // It was interrupted, with its helpers, or begins anew.
        if state == AgentState::Idle {
            self.blocked.clear();
        }
    }

    fn hear_of_helper(&mut self, helper: String, state: AgentState, at: DateTime<Utc>) {
        let known = self.blocked.get(&helper);
        if known.is_some_and(|known| at < known.since) {
            return;
        }
        match state {
            AgentState::Blocked { on } => {
                let since = known
                    .filter(|known| known.on == on)
                    .map_or(at, |known| known.since);
                self.blocked.insert(helper, HelperBlocked { on, since });
            }
            _ => {
                self.blocked.remove(&helper);
            }
        }
    }

    /// What the agent does, or `None` when it did not say or runs no more.
    pub fn status(&self) -> Option<AgentStatus> {
        let is_blocked = |own: &AgentStatus| matches!(own.state, AgentState::Blocked { .. });
        if self.own.as_ref().is_some_and(is_blocked) {
            return self.own;
        }
        let first = self.blocked.values().min_by_key(|helper| helper.since);
        let helper = first.map(|helper| AgentStatus {
            state: AgentState::Blocked { on: helper.on },
            since: helper.since,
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

    fn at(second: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(second, 0).unwrap()
    }

    fn after(events: &[(i64, AgentEvent)]) -> Option<AgentStanding> {
        events.iter().fold(None, |before, (second, event)| {
            let report = AgentReport {
                cli: AgentCli::Claude,
                at: at(*second),
                event: event.clone(),
            };
            AgentStanding::after(before, report)
        })
    }

    fn status(events: &[(i64, AgentEvent)]) -> Option<(AgentState, i64)> {
        let status = after(events)?.status()?;
        Some((status.state, status.since.timestamp()))
    }

    fn own(state: AgentState) -> AgentEvent {
        AgentEvent::Became {
            state,
            helper: None,
        }
    }

    fn of_helper(state: AgentState) -> AgentEvent {
        AgentEvent::Became {
            state,
            helper: Some("a7".to_owned()),
        }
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
        let started_anew = [
            (1, AgentEvent::Started),
            (5, AgentEvent::Started),
            (4, own(AgentState::Working)),
        ];

        assert_eq!(status(&events), Some((AgentState::Done, 5)));
        assert_eq!(status(&started_anew), None);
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
    fn a_helper_that_works_does_not_answer_for_the_agent() {
        let events = [
            (1, AgentEvent::Started),
            (2, own(PERMISSION)),
            (3, of_helper(AgentState::Working)),
        ];

        assert_eq!(status(&events), Some((PERMISSION, 2)));
    }

    #[test]
    fn an_interrupted_agent_is_idle_and_so_are_its_helpers() {
        let events = [
            (1, AgentEvent::Started),
            (2, of_helper(PERMISSION)),
            (3, own(AgentState::Idle)),
        ];

        assert_eq!(status(&events), Some((AgentState::Idle, 3)));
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
                (3, AgentEvent::Ended),
                (4, own(AgentState::Done)),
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
    fn what_was_seen_later_counts_and_what_is_held_when_it_is_as_late() {
        let earlier = after(&[(1, AgentEvent::Started)]);
        let later = after(&[(1, AgentEvent::Started), (2, own(AgentState::Working))]);
        let mut ended = later.clone();
        ended.as_mut().unwrap().end(at(2));

        for (held, other, counts) in [
            (&earlier, &later, &later),
            (&later, &earlier, &later),
            (&ended, &later, &ended),
            (&None, &later, &later),
            (&later, &None, &later),
        ] {
            assert_eq!(AgentStanding::later(held.clone(), other.clone()), *counts);
        }
        assert_eq!(ended.unwrap().status(), None);
    }
}
