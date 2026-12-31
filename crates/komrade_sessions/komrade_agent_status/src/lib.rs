//! What the agent of a session does, from what is reported of it, sans-IO.
//!
//! [`AgentStanding::after`] takes one report after the other. Which sessions there are is not known here: a session is a
//! terminal in a directory, and may have no agent. It reads no file, starts no process and asks no clock.
//!
//! The hooks of an agent run next to each other, so their reports arrive in any order. Which came later is told by the
//! [`order`](Moment::order) of each, never by the clock on the wall, which may be set back.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use komrade_agents::{
    AgentCli, AgentEvent, AgentState, BlockedOn, ConversationId, Speaker, WantsToRun,
};

/// The end of a turn of a helper is said by hooks that nobody waits for. One may start late, once the helper has a new turn
/// and asks something in it: up to so many microseconds after that, it proves nothing.
const MAY_START_LATE: u64 = 2_000_000;

/// When something happened, on one machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// By the clock on the wall, to be shown.
    pub at: DateTime<Utc>,
    /// In microseconds, by a clock that every process of the machine reads and that nobody sets. It begins anew when the
    /// machine does.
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

/// A conversation of an agent CLI, which that can go on with later. Nothing that was said in it is here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    pub cli: AgentCli,
    pub id: ConversationId,
}

/// That something happened to the agent of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentReport {
    pub cli: AgentCli,
    pub run: AgentRun,
    /// The process of the agent that says it, when it is one that does.
    pub process: Option<u32>,
    pub moment: Moment,
    /// The conversation that the agent was in, when this says it.
    pub conversation: Option<ConversationId>,
    /// What the event asks me to allow, when it asks for a permission and says that.
    pub wants: Option<WantsToRun>,
    pub event: AgentEvent,
}

/// What an agent does, and since when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentStatus {
    pub state: AgentState,
    pub since: DateTime<Utc>,
}

impl AgentStatus {
    fn is_blocked(self) -> bool {
        matches!(self.state, AgentState::Blocked { .. })
    }
}

/// That the agent of a session stopped, waits for me or is gone, by its [status](AgentStanding::status).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentStatusChange {
    /// `None` when it had not said what it does.
    pub from: Option<AgentState>,
    /// `None` when it is gone.
    pub to: Option<AgentState>,
    pub at: DateTime<Utc>,
}

/// What is known of a helper of an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperStanding {
    /// The [`order`](Moment::order) of the last thing that it said.
    pub heard: u64,
    /// Whether a turn of it runs, as far as it said.
    pub works: bool,
    /// `None` while it goes on without me.
    pub blocked: Option<HelperBlocked>,
    /// As [`AgentStanding::went_on`], by what only a helper says whose turn is over: a tool of it that is through may have
    /// run next to one that waits.
    pub went_on: u64,
}

impl HelperStanding {
    /// That it waits for me, as far as that is known.
    fn waits(&self) -> Option<AgentStatus> {
        self.waits_as().map(HelperBlocked::status)
    }

    fn waits_as(&self) -> Option<&HelperBlocked> {
        let blocked = self.blocked.as_ref();
        blocked.filter(|blocked| blocked.asked.is_none())
    }
}

/// That a helper cannot go on without me.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperBlocked {
    pub on: Option<BlockedOn>,
    pub since: DateTime<Utc>,
    /// The [`order`](Moment::order) of when it asked for a permission, while that may be [granted at once](Asked).
    pub asked: Option<u64>,
    /// As [`AgentStanding::wants`].
    pub wants: Option<WantsToRun>,
}

impl HelperBlocked {
    fn status(&self) -> AgentStatus {
        AgentStatus {
            state: AgentState::Blocked { on: self.on },
            since: self.since,
        }
    }
}

/// That an agent asked for a permission, while no prompt is known to wait for me.
///
/// A hook of mine or a rule may grant it at once, and nothing says so before the tool is through. An agent CLI says of a
/// prompt that it waits when it did so for a while.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    /// The [`order`](Moment::order) of when it asked.
    pub order: u64,
    /// What the agent did before.
    pub before: Option<AgentStatus>,
}

/// That I interrupted the agent itself, or cleared its conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interrupted {
    /// The [`order`](Moment::order) of that.
    pub order: u64,
    /// As [`AgentStanding::went_on`], of the last thing before it: what the agent asked since then still stood.
    pub after: u64,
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
    /// Only while its own state is that it is blocked on a permission.
    pub asked: Option<Asked>,
    /// What the agent itself asked me to allow last, while it is blocked on a permission. Nothing says which one of several
    /// waits, and an agent CLI asks when it is about to show the prompt.
    pub wants: Option<WantsToRun>,
    /// The [`order`](Moment::order) of the last thing that the agent itself said.
    pub heard: u64,
    /// The [`order`](Moment::order) of the last thing that the agent itself said which it cannot say while it waits for me.
    /// Its [state](Self::own) does not tell that: it may ask something else by now.
    pub went_on: u64,
    /// The last time that this was an interrupt.
    pub interrupted: Option<Interrupted>,
    /// The [`order`](Moment::order) of the last time that I started it, or opened another conversation in it.
    pub opened: u64,
    /// Its helpers, by their ID.
    pub helpers: BTreeMap<String, HelperStanding>,
    /// Until when what a helper said counts no more.
    pub alone: u64,
    /// Until when no helper of it can wait for me any more: the [`order`](Moment::order) of the last end of a turn after
    /// which nothing of the agent ran on.
    pub rested: u64,
    /// The helpers that waited for me as I interrupted the agent, or as it began anew, by their ID. Whether that ended
    /// them is not known. They count for no status, and are among [those that wait](Self::waiting).
    pub in_doubt: BTreeMap<String, HelperStanding>,
    /// `None` while it runs.
    pub ended: Option<u64>,
    /// The [`order`](Moment::order) of the last thing of all this.
    pub last: u64,
    /// The last conversation that the agent itself named, or one before it in the same session.
    pub conversation: Option<Conversation>,
    /// The [`order`](Moment::order) of when it was named.
    pub conversed: u64,
}

impl AgentStanding {
    /// What is known after `report`, of an agent of which `before` was known. The same report twice changes nothing.
    pub fn after(before: Option<Self>, report: AgentReport) -> Option<Self> {
        let AgentReport {
            cli,
            run,
            process,
            moment,
            conversation,
            wants,
            event,
        } = report;
        let mut standing = match before {
            Some(known) if known.run == run => known,
            before => match &event {
                AgentEvent::Started => {
                    return Some(Self::started_after(before, cli, run, moment.order));
                }
                // It said nothing before its end, so no agent is made up for it.
                AgentEvent::Ended => return before,
                AgentEvent::Opened | AgentEvent::Waits { .. } | AgentEvent::Became { .. } => {
                    let is_over = |it: &Self| it.ended.is_some_and(|end| moment.order > end);
                    match before {
                        Some(another) if !is_over(&another) => return Some(another),
                        // On a slow disk the start of an agent may be nowhere. One that says something once no other agent
                        // is there did start, and all that it says comes after that.
                        before => {
                            let start = moment.order.saturating_sub(1);
                            Self::started_after(before, cli, run, start)
                        }
                    }
                }
            },
        };
        // The last hook of an agent may be overtaken by its exit, and still says what the agent finished.
        let is_late = standing.ended.is_some_and(|end| moment.order > end);
        if is_late || !standing.is_said_by(process) {
            return Some(standing);
        }
        if let Some(id) = conversation
            && moment.order > standing.conversed
        {
            standing.conversation = Some(Conversation { cli, id });
            standing.conversed = moment.order;
        }
        match event {
            AgentEvent::Started => return Some(standing),
            AgentEvent::Ended => standing.ended = Some(moment.order),
            AgentEvent::Opened => standing.open(moment),
            AgentEvent::Waits { on } => standing.wait(on, moment),
            AgentEvent::Became { state, who } => match who {
                Speaker::Agent => standing.hear(state, wants, moment),
                Speaker::AgentAlone => {
                    standing.hear(state, wants, moment);
                    standing.leave_helpers(state, moment.order);
                }
                Speaker::Helper { id } => standing.hear_of_helper(id, state, wants, moment),
            },
        }
        standing.last = standing.last.max(moment.order);
        if standing.ended.is_some() {
            standing.leave_what_it_finished();
        }
        Some(standing)
    }

    /// Of what is known of the agent of one session, `held` or what its hooks `left`, that which knows more. The hooks
    /// leave each start first, so when these are two starts, the one that is not held is the later one, unless its agent
    /// ended before the other said something: the start of that one is not left yet on a slow disk.
    pub fn later(held: Option<Self>, left: Option<Self>) -> Option<Self> {
        match (held, left) {
            (Some(mut held), Some(left)) if held.run == left.run && left.last <= held.last => {
                // What is left has only an end that was said, and that goes before one that was seen.
                if left.ended.is_some() && left.ended != held.ended {
                    held.ended = left.ended;
                    held.leave_what_it_finished();
                }
                Some(held)
            }
            (Some(held), Some(left))
                if held.run != left.run
                    && held.ended.is_none()
                    && left.ended.is_some_and(|end| end < held.last) =>
            {
                Some(held)
            }
            (held, None) => held,
            (_, left) => left,
        }
    }

    /// The agent that `run` started at `order` in the session of `before`, which said nothing yet.
    fn started_after(before: Option<Self>, cli: AgentCli, run: AgentRun, order: u64) -> Self {
        Self {
            conversation: before.and_then(|it| it.conversation),
            ..Self::started(cli, run, order)
        }
    }

    fn started(cli: AgentCli, run: AgentRun, order: u64) -> Self {
        Self {
            cli,
            run,
            process: None,
            own: None,
            asked: None,
            wants: None,
            heard: order,
            went_on: 0,
            interrupted: None,
            opened: 0,
            helpers: BTreeMap::new(),
            alone: order,
            rested: order,
            in_doubt: BTreeMap::new(),
            ended: None,
            last: order,
            conversation: None,
            conversed: 0,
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

    /// Whether `process` is the agent that `run` started, and it runs. One that did not speak yet is not.
    pub fn is_process(&self, run: &AgentRun, process: u32) -> bool {
        self.run == *run && self.ended.is_none() && self.process == Some(process)
    }

    /// Whether it does nothing because its last turn came to its end, in `conversation`, and may be woken for its mail. One
    /// that I stopped, or in which I cleared, resumed or forked a conversation, stays as I left it, and so does one that had
    /// no turn yet.
    pub fn rests(&self, conversation: &str) -> bool {
        // That it is idle says that I looked since, or that I stopped it.
        let is_over = self.status().is_some_and(|status| match status.state {
            AgentState::Idle | AgentState::Done | AgentState::Error => true,
            AgentState::Working | AgentState::Blocked { .. } => false,
        });
        let stopped = self.interrupted.map_or(0, |it| it.order);
        let named = self.conversation.as_ref();
        self.ended.is_none()
            && is_over
            && self.went_on > stopped.max(self.opened)
            && named.is_some_and(|it| it.id.as_str() == conversation)
    }

    /// Whether `process`, or `helper` of it, still waits for me since it asked for something at `order`.
    pub fn waits_since(
        &self,
        run: &AgentRun,
        process: Option<u32>,
        helper: Option<&str>,
        order: u64,
    ) -> WaitsSince {
        if self.run != *run {
            return match order < self.last {
                true => WaitsSince::Gone,
                // Its hooks may tell of it before its start is known here.
                false => WaitsSince::NotKnown,
            };
        }
        if self.ended.is_some() {
            return WaitsSince::Gone;
        }
        if process.is_some() && self.process.is_some() && process != self.process {
            return WaitsSince::NotKnown;
        }
        let Some(helper) = helper else {
            let interrupted = self.interrupted;
            let stood = interrupted.is_some_and(|it| it.after <= order && order < it.order);
            return match self.went_on > order {
                true if stood => WaitsSince::Interrupted,
                true => WaitsSince::WentOn,
                false => WaitsSince::Waits,
            };
        };
        let known = self.helpers.get(helper);
        let known = known.or_else(|| self.in_doubt.get(helper));
        let ended = known.map_or(0, |it| it.went_on);
        if self.rested > order || ended > order.saturating_add(MAY_START_LATE) {
            return WaitsSince::WentOn;
        }
        match ended > order {
            true => WaitsSince::NotKnown,
            false => WaitsSince::Waits,
        }
    }

    /// That the agent itself and each helper of it, by its ID, waits for me. A permission counts once a prompt
    /// [waits](Asked).
    pub fn waiting(&self) -> Vec<Waiting<'_>> {
        if self.ended.is_some() {
            return Vec::new();
        }
        let own = self.own_waited_for().and_then(|status| match status.state {
            AgentState::Blocked { on } => Some(Waiting {
                helper: None,
                on,
                wants: self
                    .wants
                    .as_ref()
                    .filter(|_| on == Some(BlockedOn::Permission)),
                since: status.since,
            }),
            AgentState::Idle | AgentState::Working | AgentState::Done | AgentState::Error => None,
        });
        let helpers = self.helpers.iter().chain(&self.in_doubt);
        let helpers = helpers.filter_map(|(id, it)| {
            let blocked = it.waits_as()?;
            Some(Waiting {
                helper: Some(id),
                on: blocked.on,
                wants: blocked.wants.as_ref(),
                since: blocked.since,
            })
        });
        own.into_iter().chain(helpers).collect()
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
        self.in_doubt.clear();
        self.own = self
            .own
            .filter(|own| matches!(own.state, AgentState::Done | AgentState::Error));
        self.asked = None;
        self.wants = None;
    }

    /// The agent said at `order` that it does `state`, and names no helper that works on.
    fn leave_helpers(&mut self, state: AgentState, order: u64) {
        self.alone = self.alone.max(order);
        let left = self.helpers.extract_if(.., |_, it| it.heard <= order);
        let left: Vec<_> = left.collect();
        match state {
            AgentState::Done | AgentState::Error => {
                self.rested = self.rested.max(order);
                self.in_doubt.retain(|_, it| it.heard > order);
            }
            // I stopped what the agent itself does. A helper in the background may not have noticed.
            AgentState::Idle | AgentState::Working | AgentState::Blocked { .. } => {
                let waited = left.into_iter().filter(|(_, it)| it.blocked.is_some());
                self.in_doubt.extend(waited);
            }
        }
    }

    /// It takes no place in the order: the prompt that the agent was started with may be said first, with an earlier one.
    fn open(&mut self, moment: Moment) {
        self.opened = self.opened.max(moment.order);
        let state = AgentState::Idle;
        let since = moment.at;
        self.own.get_or_insert(AgentStatus { state, since });
    }

    /// Nothing says who waits. What was asked for a permission is what waits for one, and anything else counts as the
    /// agent, and only when it says something new. A question is new also while the agent itself asked for a permission
    /// that may have been granted: a tool that runs asks it. After that of a helper it may be the helper's, which nothing
    /// that the agent does would end, so it is left out.
    fn wait(&mut self, on: BlockedOn, moment: Moment) {
        if on == BlockedOn::Permission && self.confirm(moment.order) {
            return;
        }
        let is_new = self.asked.is_some() || !self.status().is_some_and(AgentStatus::is_blocked);
        if is_new && moment.order > self.last {
            self.hear(AgentState::Blocked { on: Some(on) }, None, moment);
            self.asked = None;
        }
    }

    fn hear(&mut self, state: AgentState, wants: Option<WantsToRun>, moment: Moment) {
        if !matches!(state, AgentState::Blocked { .. }) {
            self.go_on(state, moment.order);
        }
        if moment.order <= self.heard {
            return;
        }
        self.heard = moment.order;
        self.wants = wants.filter(|_| asks_for_a_permission(state));
        // Nothing says that I granted a permission whose prompt waited. The next one that it asks for has a prompt of its
        // own, which I may not have seen.
        let is_the_next = asks_for_a_permission(state) && self.asked.is_none();
        if is_the_next || self.own.is_none_or(|own| own.state != state) {
            let before = self.own_waited_for();
            let order = moment.order;
            self.asked = asks_for_a_permission(state).then_some(Asked { order, before });
            self.own = Some(AgentStatus {
                state,
                since: moment.at,
            });
        }
    }

    /// The agent itself said at `order` that it does `state`, which it cannot say while it waits for me. Something later
    /// may have been heard before this: a hook may be slow.
    fn go_on(&mut self, state: AgentState, order: u64) {
        let interrupted = self.interrupted.as_mut();
        if let Some(interrupted) = interrupted.filter(|it| order < it.order) {
            interrupted.after = interrupted.after.max(order);
        }
        // Its turns end as done or failed, so nothing but me makes it idle.
        if state == AgentState::Idle && order > self.went_on {
            let after = self.went_on;
            self.interrupted = Some(Interrupted { order, after });
        }
        self.went_on = self.went_on.max(order);
    }

    fn hear_of_helper(
        &mut self,
        id: String,
        state: AgentState,
        wants: Option<WantsToRun>,
        moment: Moment,
    ) {
        let known = self.helpers.get(&id).cloned();
        let heard = known.as_ref().map_or(self.alone, |known| known.heard);
        let is_through = !matches!(state, AgentState::Blocked { .. } | AgentState::Working);
        if moment.order <= heard {
            if is_through {
                if let Some(helper) = self.helpers.get_mut(&id) {
                    helper.went_on = helper.went_on.max(moment.order);
                }
                self.in_doubt
                    .retain(|it, helper| *it != id || helper.heard > moment.order);
            }
            return;
        }
        let doubted = self.in_doubt.remove(&id);
        let went_on = known.as_ref().or(doubted.as_ref());
        let went_on = went_on.map_or(0, |known| known.went_on);
        let went_on = if is_through { moment.order } else { went_on };
        let blocked = match state {
            AgentState::Blocked { on } => {
                let before = known.and_then(|known| known.blocked);
                let before = before.filter(|before| before.on == on);
                let blocked = before.unwrap_or(HelperBlocked {
                    on,
                    since: moment.at,
                    asked: asks_for_a_permission(state).then_some(moment.order),
                    wants: None,
                });
                let wants = wants.filter(|_| asks_for_a_permission(state));
                Some(HelperBlocked { wants, ..blocked })
            }
            _ => None,
        };
        let heard = moment.order;
        let works = state == AgentState::Working;
        let standing = HelperStanding {
            heard,
            works,
            blocked,
            went_on,
        };
        self.helpers.insert(id, standing);
    }

    /// What the agent does, or `None` when it did not say or runs no more.
    pub fn status(&self) -> Option<AgentStatus> {
        let blocked = self
            .helpers
            .values()
            .filter_map(|helper| helper.blocked.as_ref());
        first_blocked(self.own, blocked.map(HelperBlocked::status))
    }

    /// What someone would look for in what became of the agent since `before`, as is known at `now`, in the order in
    /// which it happened: that the agent itself is blocked, done, failed or gone, and that a helper of it is blocked,
    /// each also while the [status](Self::status) says something else. That it works or is idle is not, and neither is
    /// that I looked, which is no change that this is asked about.
    ///
    /// A permission is one once a prompt [waits](Asked) for me. The start of another agent ends nothing: its predecessor
    /// was gone before.
    pub fn changes_since(&self, before: Option<&Self>, now: Moment) -> Vec<AgentStatusChange> {
        let mut from = before.and_then(Self::waited_for).map(|left| left.state);
        let before = before.filter(|before| before.run == self.run);
        if self.status().is_none() {
            let gone = from
                .filter(|_| before.is_some())
                .map(|from| AgentStatusChange {
                    from: Some(from),
                    to: None,
                    at: now.at,
                });
            return gone.into_iter().collect();
        }
        let is_looked_for = |own: &AgentStatus| match own.state {
            AgentState::Blocked { .. } | AgentState::Done | AgentState::Error => true,
            AgentState::Idle | AgentState::Working => false,
        };
        let own = self.own_waited_for().filter(is_looked_for);
        let own = own.filter(|_| own != before.and_then(Self::own_waited_for));
        let helpers = self.helpers.iter().filter_map(|(id, helper)| {
            let waits = helper.waits()?;
            let waited = before.and_then(|before| before.helpers.get(id)?.waits());
            (waited != Some(waits)).then_some(waits)
        });
        let mut became: Vec<AgentStatus> = own.into_iter().chain(helpers).collect();
        became.sort_by_key(|status| status.since);
        let changes = became.into_iter().map(|status| AgentStatusChange {
            from: from.replace(status.state),
            to: Some(status.state),
            at: status.since,
        });
        changes.collect()
    }

    /// The status, where a permission counts only once a prompt waits for me.
    fn waited_for(&self) -> Option<AgentStatus> {
        let waits = self.helpers.values().filter_map(HelperStanding::waits);
        first_blocked(self.own_waited_for(), waits)
    }

    fn own_waited_for(&self) -> Option<AgentStatus> {
        self.asked.map_or(self.own, |asked| asked.before)
    }

    /// Takes that a prompt waits for a permission since before `order`, and says whether any was asked for. Nothing says
    /// whose it is, so it counts for each that is open.
    fn confirm(&mut self, order: u64) -> bool {
        let own = self.asked.take_if(|asked| asked.order < order).is_some();
        let helpers = self.helpers.values_mut();
        let blocked = helpers.filter_map(|helper| helper.blocked.as_mut());
        let confirmed = blocked.filter_map(|blocked| blocked.asked.take_if(|asked| *asked < order));
        confirmed.count() > 0 || own
    }

    /// Whether a turn of the agent itself or of a helper runs, also while its [status](Self::status) says that another
    /// one waits for me.
    pub fn works(&self) -> bool {
        let own = self.own.map(|own| own.state);
        own == Some(AgentState::Working) || self.helpers.values().any(|helper| helper.works)
    }
}

/// The status of an agent that does `own` itself, and whose helpers are blocked as `helpers` says.
fn first_blocked(
    own: Option<AgentStatus>,
    helpers: impl Iterator<Item = AgentStatus>,
) -> Option<AgentStatus> {
    if own.is_some_and(AgentStatus::is_blocked) {
        return own;
    }
    helpers.min_by_key(|blocked| blocked.since).or(own)
}

fn asks_for_a_permission(state: AgentState) -> bool {
    let on = Some(BlockedOn::Permission);
    state == AgentState::Blocked { on }
}

/// That the agent itself or a helper of it waits for me.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting<'a> {
    /// The ID of the helper. `None` for the agent itself.
    pub helper: Option<&'a str>,
    pub on: Option<BlockedOn>,
    /// What it asks me to allow.
    pub wants: Option<&'a WantsToRun>,
    pub since: DateTime<Utc>,
}

/// Whether somebody still waits for me since a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitsSince {
    Waits,
    /// They did something after it that they cannot do while they wait.
    WentOn,
    /// I interrupted them, and they did nothing between that and what they asked.
    Interrupted,
    /// Their agent runs no more.
    Gone,
    NotKnown,
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERMISSION: AgentState = AgentState::Blocked {
        on: Some(BlockedOn::Permission),
    };

    fn order_at(second: u32) -> u64 {
        u64::from(second) * 1_000_000
    }

    fn moment(second: u32) -> Moment {
        Moment {
            at: DateTime::from_timestamp(second.into(), 0).unwrap(),
            order: order_at(second),
        }
    }

    fn report(second: u32, event: AgentEvent) -> AgentReport {
        AgentReport {
            cli: AgentCli::Claude,
            run: AgentRun::new("one"),
            process: Some(100),
            moment: moment(second),
            conversation: None,
            wants: None,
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

    #[test]
    fn an_agent_rests_once_a_turn_of_it_ended_by_itself() {
        use AgentState::{Done, Error, Idle, Working};
        let rests = |events: &[(u32, AgentEvent)], look: bool| {
            let mut standing = after(&[&[(1, AgentEvent::Started)], events].concat()).unwrap();
            standing.conversation = Some(Conversation {
                cli: AgentCli::Claude,
                id: ConversationId::new("7c41e0b2").unwrap(),
            });
            if look {
                standing.look(moment(20));
            }
            standing.rests("7c41e0b2")
        };
        let worked = (2, own(Working));
        for (events, expected) in [
            (vec![worked.clone(), (3, alone(Done))], true),
            (vec![worked.clone(), (3, own(Error))], true),
            (vec![worked.clone()], false),
            (vec![worked.clone(), (3, own(QUESTION))], false),
            (vec![(2, AgentEvent::Opened)], false),
            // I stopped it, or cleared its conversation.
            (vec![worked.clone(), (3, alone(Idle))], false),
            (
                vec![worked.clone(), (3, own(Done)), (4, alone(Idle))],
                false,
            ),
            (
                vec![(2, alone(Idle)), (3, own(Working)), (4, own(Done))],
                true,
            ),
            (
                vec![worked.clone(), (3, own(Done)), (4, AgentEvent::Ended)],
                false,
            ),
        ] {
            assert_eq!(rests(&events, false), expected, "{events:?}");
            assert_eq!(rests(&events, true), expected, "I looked: {events:?}");
        }
    }

    #[test]
    fn an_agent_in_which_i_opened_another_conversation_rests_once_a_turn_of_that_ended() {
        use AgentState::{Done, Working};
        let names = |second, id: &str, event| AgentReport {
            conversation: Some(ConversationId::new(id).unwrap()),
            ..report(second, event)
        };
        let resumed = names(4, "b", AgentEvent::Opened);
        // A fork names none before my first prompt.
        let forked = report(4, AgentEvent::Opened);
        for opened in [resumed, forked] {
            let mut standing = None;
            for report in [
                report(1, AgentEvent::Started),
                names(2, "a", own(Working)),
                names(3, "a", alone(Done)),
            ] {
                standing = AgentStanding::after(standing, report);
            }
            assert!(standing.as_ref().unwrap().rests("a"));

            standing = AgentStanding::after(standing, opened);
            for conversation in ["a", "b"] {
                assert!(!standing.as_ref().unwrap().rests(conversation));
            }

            for report in [names(5, "b", own(Working)), names(6, "b", alone(Done))] {
                standing = AgentStanding::after(standing, report);
            }
            assert!(standing.as_ref().unwrap().rests("b"));
            assert!(
                !standing.unwrap().rests("a"),
                "it waits since a turn before"
            );
        }
    }

    #[test]
    fn the_last_conversation_that_the_agent_named_outlives_it() {
        let named = |second, id: &str, run: &str| AgentReport {
            run: AgentRun::new(run),
            conversation: Some(ConversationId::new(id).unwrap()),
            ..report(second, own(AgentState::Working))
        };
        let started = |second, run: &str| AgentReport {
            run: AgentRun::new(run),
            ..report(second, AgentEvent::Started)
        };
        let mut standing = None;
        for (report, last) in [
            (started(1, "one"), None),
            (named(3, "b", "one"), Some("b")),
            // It was overtaken by a later hook.
            (named(2, "a", "one"), Some("b")),
            (named(4, "c", "one"), Some("c")),
            (report(5, AgentEvent::Ended), Some("c")),
            // One that has nothing to say yet.
            (started(6, "two"), Some("c")),
            (named(7, "d", "one"), Some("c")),
            (named(8, "e", "two"), Some("e")),
        ] {
            let said = format!("{report:?}");
            standing = AgentStanding::after(standing, report);
            let known = standing.as_ref().and_then(|it| it.conversation.as_ref());
            assert_eq!(known.map(|it| it.id.as_str()), last, "{said}");
        }
    }

    #[test]
    fn who_asked_waits_until_they_say_later_that_they_go_on() {
        use AgentState::{Done, Idle, Working};
        let run = AgentRun::new("one");
        let since = |events: &[(u32, AgentEvent)], helper, second| {
            let standing = after(events).unwrap();
            standing.waits_since(&run, Some(100), helper, order_at(second))
        };
        let asked = [
            (1, AgentEvent::Started),
            (2, own(Working)),
            // The hook that says it is slow: what asked at 3 is known before.
        ];
        assert_eq!(since(&asked, None, 3), WaitsSince::Waits);

        // It asked at 3 and again at 6, and what it said between them comes last.
        let twice = [
            (1, AgentEvent::Started),
            (3, own(QUESTION)),
            (6, own(QUESTION)),
            (5, own(Working)),
        ];
        assert_eq!(since(&twice, None, 3), WaitsSince::WentOn);
        assert_eq!(since(&twice, None, 6), WaitsSince::Waits);

        let of_a_helper = [
            (1, AgentEvent::Started),
            (3, of_helper(QUESTION)),
            (4, own(Working)),
            // Another tool of it is through.
            (5, of_helper(Working)),
        ];
        assert_eq!(since(&of_a_helper, Some("a7"), 3), WaitsSince::Waits);
        for end in [of_helper(Done), alone(Done)] {
            let ended = [&of_a_helper[..], &[(6, end)]].concat();
            assert_eq!(since(&ended, Some("a7"), 3), WaitsSince::WentOn);
        }
        // Nor does it matter that I interrupted the agent before.
        let later = [(6, alone(Idle)), (7, of_helper(Done))];
        let ended = [&of_a_helper[..], &later].concat();
        assert_eq!(since(&ended, Some("a7"), 3), WaitsSince::WentOn);
        let gone = [&twice[..], &[(7, AgentEvent::Ended)]].concat();
        assert_eq!(since(&gone, None, 6), WaitsSince::Gone);
    }

    #[test]
    fn what_the_agent_asked_stood_still_when_an_interrupt_is_the_first_thing_after_it() {
        use AgentState::{Idle, Working};
        let run = AgentRun::new("one");
        let before = [(1, AgentEvent::Started), (2, own(Working))];
        let asks = (3, own(QUESTION));
        for (then, expected) in [
            (
                vec![asks.clone(), (4, alone(Idle))],
                WaitsSince::Interrupted,
            ),
            // The hook that says that it asks is slow.
            (
                vec![(4, alone(Idle)), asks.clone()],
                WaitsSince::Interrupted,
            ),
            (
                vec![asks.clone(), (4, alone(Idle)), (5, own(Working))],
                WaitsSince::Interrupted,
            ),
            // I answered in its terminal, and interrupted what it did then.
            (
                vec![asks.clone(), (4, own(Working)), (5, alone(Idle))],
                WaitsSince::WentOn,
            ),
            (
                vec![asks.clone(), (5, alone(Idle)), (4, own(Working))],
                WaitsSince::WentOn,
            ),
            // What it did before the interrupt is not known.
            (
                vec![asks.clone(), (5, own(Working)), (4, alone(Idle))],
                WaitsSince::WentOn,
            ),
            // A helper next to it was interrupted.
            (vec![asks.clone(), (4, of_helper(Idle))], WaitsSince::Waits),
        ] {
            let standing = after(&[&before[..], &then].concat()).unwrap();
            let since = standing.waits_since(&run, Some(100), None, order_at(3));
            assert_eq!(since, expected, "{then:?}");
        }
        let interrupted_before = [&before[..], &[(3, alone(Idle)), (4, own(QUESTION))]].concat();
        let standing = after(&interrupted_before).unwrap();
        let since = standing.waits_since(&run, Some(100), None, order_at(4));
        assert_eq!(since, WaitsSince::Waits);
    }

    #[test]
    fn the_end_of_a_turn_of_a_helper_that_may_be_said_late_does_not_end_what_it_asks_next() {
        use AgentState::Done;
        let run = AgentRun::new("one");
        let since = |more: &[(u32, AgentEvent)]| {
            let asked = [(1, AgentEvent::Started), (3, of_helper(QUESTION))];
            let standing = after(&[&asked[..], more].concat()).unwrap();
            standing.waits_since(&run, Some(100), Some("a7"), order_at(3))
        };
        assert_eq!(since(&[(4, of_helper(Done))]), WaitsSince::NotKnown);
        assert_eq!(since(&[(5, of_helper(Done))]), WaitsSince::NotKnown);
        assert_eq!(since(&[(6, of_helper(Done))]), WaitsSince::WentOn);
        // The hook that says this is waited for.
        let at_rest = [(4, of_helper(Done)), (4, alone(Done))];
        assert_eq!(since(&at_rest), WaitsSince::WentOn);
    }

    #[test]
    fn each_who_waits_is_told_and_a_permission_once_its_prompt_does() {
        let waiting = |events: &[(u32, AgentEvent)]| {
            let standing = after(events).unwrap();
            let waiting = standing.waiting().into_iter();
            let waiting = waiting.map(|it| (it.helper.map(str::to_owned), it.on));
            waiting.collect::<Vec<_>>()
        };
        let both = [
            (1, AgentEvent::Started),
            (2, own(PERMISSION)),
            (3, of_helper(QUESTION)),
        ];
        let helper = (Some("a7".to_owned()), Some(BlockedOn::Question));
        assert_eq!(waiting(&both), std::slice::from_ref(&helper));
        let prompt = [&both[..], &[(4, PROMPT_WAITS)]].concat();
        let permission = (None, Some(BlockedOn::Permission));
        assert_eq!(waiting(&prompt), [permission, helper]);
    }

    #[test]
    fn who_waits_for_a_permission_says_for_which_command_until_it_goes_on() {
        let asks = |second, who, command: Option<&str>| AgentReport {
            wants: command.map(WantsToRun::new),
            ..report(
                second,
                AgentEvent::Became {
                    state: PERMISSION,
                    who,
                },
            )
        };
        let helper = || Speaker::Helper {
            id: "a7".to_owned(),
        };
        let prompt = |second| report(second, PROMPT_WAITS);
        let wants = |reports: &[AgentReport]| {
            let started = [report(1, AgentEvent::Started)];
            let all = started.iter().chain(reports).cloned();
            let standing = all.fold(None, AgentStanding::after).unwrap();
            let waiting = standing.waiting().into_iter();
            let waiting = waiting.map(|it| it.wants.map(|it| it.as_str().to_owned()));
            waiting.collect::<Vec<_>>()
        };
        let [one, two] = ["cargo test", "git push"].map(|it| Some(it.to_owned()));
        let of_both = [
            asks(2, Speaker::Agent, Some("cargo test")),
            asks(3, helper(), Some("git push")),
            prompt(9),
        ];
        assert_eq!(wants(&of_both), [one.clone(), two.clone()]);

        // The last one that it asked for is the one that is about to be shown, also when the hook of another is slow.
        for who in [Speaker::Agent, helper()] {
            let next = [
                asks(2, who.clone(), Some("cargo test")),
                prompt(9),
                asks(20, who.clone(), Some("git push")),
                asks(15, who.clone(), Some("ls")),
                prompt(26),
            ];
            assert_eq!(wants(&next), std::slice::from_ref(&two), "{who:?}");
            // One that nothing is known of takes nothing over.
            let unknown = [&next[..], &[asks(30, who.clone(), None), prompt(36)]].concat();
            assert_eq!(wants(&unknown), [None], "{who:?}");
        }

        let works = report(10, own(AgentState::Working));
        let standing = [&of_both[..], &[works]].concat();
        assert_eq!(wants(&standing), [two]);
        let asks_me = report(10, own(QUESTION));
        let standing = [&of_both[..1], &[prompt(9), asks_me]].concat();
        assert_eq!(wants(&standing), [None]);
    }

    #[test]
    fn a_helper_that_waits_still_may_after_i_interrupted_its_agent_which_is_idle_all_the_same() {
        let run = AgentRun::new("one");
        let interrupted = [
            (1, AgentEvent::Started),
            (2, own(AgentState::Working)),
            (3, of_helper(QUESTION)),
            (4, alone(AgentState::Idle)),
        ];
        let waits = |more: &[(u32, AgentEvent)]| {
            let standing = after([&interrupted[..], more].concat().as_slice()).unwrap();
            let since = standing.waits_since(&run, Some(100), Some("a7"), order_at(3));
            (since, standing.waiting().len())
        };
        assert_eq!(status(&interrupted), Some((AgentState::Idle, 4)));
        assert_eq!(waits(&[]), (WaitsSince::Waits, 1));
        assert_eq!(waits(&[(5, own(AgentState::Working))]).1, 1);
        let at_rest = (6, alone(AgentState::Done));
        assert_eq!(waits(&[at_rest]), (WaitsSince::WentOn, 0));
        // It works on, and its question may stand next to that.
        let works = (6, of_helper(AgentState::Working));
        assert_eq!(waits(&[works]), (WaitsSince::Waits, 0));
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

    /// What each of `events` changes that someone would look for: what the status was, what it is, and since when.
    fn changes(events: &[(u32, AgentEvent)]) -> Vec<(Option<AgentState>, Option<AgentState>, i64)> {
        let mut standing = None;
        let mut changes = Vec::new();
        for (second, event) in events {
            let after = AgentStanding::after(standing.clone(), report(*second, event.clone()));
            if let Some(after) = &after {
                let since = after.changes_since(standing.as_ref(), moment(*second));
                changes.extend(since.iter().map(|it| (it.from, it.to, it.at.timestamp())));
            }
            standing = after;
        }
        changes
    }

    const PROMPT_WAITS: AgentEvent = AgentEvent::Waits {
        on: BlockedOn::Permission,
    };

    const QUESTION: AgentState = AgentState::Blocked {
        on: Some(BlockedOn::Question),
    };

    #[test]
    fn a_turn_changes_something_once_when_it_ends_and_once_for_each_time_that_it_waits() {
        use AgentState::{Done, Error, Idle, Working};
        let start = [
            (1, AgentEvent::Started),
            (2, AgentEvent::Opened),
            (3, own(Working)),
        ];
        let rest_of = |events: &[(u32, AgentEvent)]| changes(&[&start[..], events].concat());

        // Each batch of tools says that it works.
        let ordinary = [(4, own(Working)), (5, own(Working)), (6, alone(Done))];
        assert_eq!(rest_of(&ordinary), [(Some(Working), Some(Done), 6)]);
        let asks = [
            (4, own(PERMISSION)),
            // The notification comes some seconds after what it is about.
            (5, PROMPT_WAITS),
            (6, own(Working)),
            // It is told twice: before the tool, and as what needs a permission.
            (7, own(QUESTION)),
            (8, own(QUESTION)),
            (9, own(Working)),
            (10, alone(Done)),
        ];
        let expected = [
            (Some(Working), Some(PERMISSION), 4),
            (Some(Working), Some(QUESTION), 7),
            (Some(Working), Some(Done), 10),
        ];
        assert_eq!(rest_of(&asks), expected);
        assert_eq!(
            rest_of(&[(4, alone(Error))]),
            [(Some(Working), Some(Error), 4)]
        );
        assert_eq!(rest_of(&[(4, alone(Idle))]), [], "I interrupted it");
    }

    #[test]
    fn what_was_overtaken_is_no_change_to_look_for() {
        let done = AgentState::Done;
        let events = [
            (1, AgentEvent::Started),
            (4, own(AgentState::Working)),
            (3, own(PERMISSION)),
            (6, own(done)),
            (5, own(QUESTION)),
            (6, own(done)),
        ];
        assert_eq!(
            changes(&events),
            [(Some(AgentState::Working), Some(done), 6)]
        );
    }

    #[test]
    fn a_helper_changes_something_when_the_status_says_so_and_what_it_hid_is_not_said_again() {
        use AgentState::{Done, Working};
        let start = [(1, AgentEvent::Started), (2, own(Working))];
        let rest_of = |events: &[(u32, AgentEvent)]| changes(&[&start[..], events].concat());

        let hid_the_work = [
            (3, of_helper(Working)),
            (4, of_helper(QUESTION)),
            (5, of_helper(Working)),
            (6, of_helper(Done)),
        ];
        let blocked = (Some(Working), Some(QUESTION), 4);
        assert_eq!(rest_of(&hid_the_work), [blocked]);

        let was_done_before = [
            (3, own(Done)),
            (4, of_helper(QUESTION)),
            (5, of_helper(Working)),
        ];
        let expected = [
            (Some(Working), Some(Done), 3),
            (Some(Done), Some(QUESTION), 4),
        ];
        assert_eq!(rest_of(&was_done_before), expected);

        let ended_behind_it = [
            (4, of_helper(QUESTION)),
            (5, own(Done)),
            (6, of_helper(Working)),
        ];
        let expected = [blocked, (Some(QUESTION), Some(Done), 5)];
        assert_eq!(rest_of(&ended_behind_it), expected);
    }

    #[test]
    fn a_permission_changes_something_once_a_prompt_waits_and_not_when_it_is_granted_at_once() {
        use AgentState::{Done, Working};
        let start = [(1, AgentEvent::Started), (2, own(Working))];
        let rest_of = |events: &[(u32, AgentEvent)]| changes(&[&start[..], events].concat());
        let blocked = |at| (Some(Working), Some(PERMISSION), at);

        // The build that a hook granted takes two minutes, and the card says that it is blocked for as long.
        let granted = [(3, own(PERMISSION)), (120, own(Working)), (121, own(Done))];
        assert_eq!(rest_of(&granted), [(Some(Working), Some(Done), 121)]);

        for asks in [own(PERMISSION), of_helper(PERMISSION)] {
            // It is told again with what was left on disk, and a prompt that I leave alone says it only once.
            let waits = [(3, asks), (9, PROMPT_WAITS), (9, PROMPT_WAITS)];
            assert_eq!(rest_of(&waits), [blocked(3)]);
        }
        let exits = [(3, own(PERMISSION)), (4, AgentEvent::Ended)];
        assert_eq!(rest_of(&exits), [(Some(Working), None, 4)]);
        // It asked with no request for a permission before, and was told so of the one that was over by then.
        let alone = [(9, PROMPT_WAITS), (10, own(Working)), (8, PROMPT_WAITS)];
        assert_eq!(rest_of(&alone), [blocked(9)]);
        let of_before = [(5, own(PERMISSION)), (4, PROMPT_WAITS)];
        assert_eq!(rest_of(&of_before), []);
    }

    #[test]
    fn the_next_permission_waits_since_its_own_prompt_does_and_the_one_before_until_then() {
        use AgentState::Working;
        let waits = |events: &[(u32, AgentEvent)]| {
            let standing = after(events).unwrap();
            let waiting = standing.waiting().into_iter();
            let since = waiting.map(|it| (it.on, it.since.timestamp()));
            since.collect::<Vec<_>>()
        };
        let events = [
            (1, AgentEvent::Started),
            (2, own(Working)),
            (3, own(PERMISSION)),
            (9, PROMPT_WAITS),
            // I granted the first, and its tool is through.
            (60, own(PERMISSION)),
            (66, PROMPT_WAITS),
            (90, own(Working)),
        ];
        let permission = Some(BlockedOn::Permission);

        assert_eq!(waits(&events[..4]), [(permission, 3)]);
        assert_eq!(waits(&events[..5]), [(permission, 3)]);
        assert_eq!(waits(&events[..6]), [(permission, 60)]);
        assert_eq!(waits(&events), []);
        let told = [
            (Some(Working), Some(PERMISSION), 3),
            (Some(PERMISSION), Some(PERMISSION), 60),
        ];
        assert_eq!(changes(&events), told);
    }

    #[test]
    fn a_prompt_that_waits_counts_for_each_that_asked_for_a_permission_and_for_no_question() {
        use AgentState::Working;
        let start = [(1, AgentEvent::Started), (2, own(Working))];
        let rest_of = |events: &[(u32, AgentEvent)]| changes(&[&start[..], events].concat());

        // A hook granted the agent a long build, and its helper waits for me.
        let both = [
            (3, own(PERMISSION)),
            (10, of_helper(PERMISSION)),
            (16, PROMPT_WAITS),
            (120, own(Working)),
            (121, of_helper(Working)),
        ];
        let expected = [
            (Some(Working), Some(PERMISSION), 3),
            (Some(PERMISSION), Some(PERMISSION), 10),
        ];
        assert_eq!(rest_of(&both), expected);

        let question = [(3, own(QUESTION)), (9, PROMPT_WAITS), (10, own(Working))];
        let asked = (Some(Working), Some(QUESTION), 3);
        assert_eq!(rest_of(&question), [asked]);

        // The tool that a hook granted opens a dialog.
        let dialog = AgentEvent::Waits {
            on: BlockedOn::Question,
        };
        let in_a_tool = [(3, own(PERMISSION)), (4, dialog), (9, own(Working))];
        assert_eq!(rest_of(&in_a_tool), [(Some(Working), Some(QUESTION), 4)]);
    }

    #[test]
    fn a_dialog_of_the_tool_of_a_helper_leaves_nothing_behind_once_that_is_through() {
        use AgentState::{Done, Working};
        for does in [Working, Done] {
            let events = [
                (1, AgentEvent::Started),
                (2, own(does)),
                (3, of_helper(PERMISSION)),
                (
                    4,
                    AgentEvent::Waits {
                        on: BlockedOn::Question,
                    },
                ),
            ];
            assert_eq!(status(&events), Some((PERMISSION, 3)));
            let through = [&events[..], &[(9, of_helper(Working))]].concat();
            assert_eq!(status(&through), Some((does, 2)));
        }
    }

    #[test]
    fn what_was_heard_at_once_is_a_change_for_each_that_waits() {
        use AgentState::Working;
        let before = after(&[(1, AgentEvent::Started), (2, own(Working))]);
        let now = after(&[
            (1, AgentEvent::Started),
            (2, own(Working)),
            (3, of_helper(QUESTION)),
            (4, own(PERMISSION)),
            (10, PROMPT_WAITS),
        ])
        .unwrap();

        let changes = now.changes_since(before.as_ref(), moment(11));
        let said: Vec<_> = changes
            .iter()
            .map(|it| (it.from, it.to, it.at.timestamp()))
            .collect();
        let expected = [
            (Some(Working), Some(QUESTION), 3),
            (Some(QUESTION), Some(PERMISSION), 4),
        ];
        assert_eq!(said, expected);
    }

    #[test]
    fn an_agent_is_gone_once_unless_it_finished_something_that_i_did_not_see() {
        use AgentState::{Done, Working};
        let started = (1, AgentEvent::Started);
        let ended = |second| (second, AgentEvent::Ended);

        let at_work = [started.clone(), (2, own(Working)), ended(3), ended(4)];
        assert_eq!(changes(&at_work), [(Some(Working), None, 3)]);
        let after_it = [started.clone(), (2, own(Done)), ended(3)];
        assert_eq!(changes(&after_it), [(None, Some(Done), 2)]);
        assert_eq!(changes(&[started, ended(3)]), [], "it never said anything");
    }

    #[test]
    fn the_start_of_another_agent_is_no_change_and_what_that_does_is_one() {
        let done = own(AgentState::Done);
        let first = after(&[(1, AgentEvent::Started), (2, done.clone())]);
        let of_two = |second, event| AgentReport {
            run: AgentRun::new("two"),
            ..report(second, event)
        };

        let started = AgentStanding::after(first.clone(), of_two(3, AgentEvent::Started));
        let started = started.unwrap();
        assert_eq!(started.changes_since(first.as_ref(), moment(3)), []);

        // The daemon hears of both at once.
        let done = AgentStanding::after(Some(started), of_two(4, done)).unwrap();
        let changes = done.changes_since(first.as_ref(), moment(5));
        let said = changes.iter().map(|it| (it.to, it.at.timestamp()));
        assert!(said.eq([(Some(AgentState::Done), 4)]));
    }

    #[test]
    fn an_agent_that_did_not_say_what_it_does_has_no_status() {
        assert_eq!(status(&[(1, AgentEvent::Started)]), None);
    }

    #[test]
    fn it_is_in_a_state_since_it_came_to_it() {
        let working = own(AgentState::Working);
        let events = [(1, AgentEvent::Started), (2, working.clone()), (3, working)];

        assert_eq!(status(&events), Some((AgentState::Working, 2)));
    }

    #[test]
    fn an_agent_that_was_started_with_a_prompt_works_in_whatever_order_it_says_so() {
        let working = own(AgentState::Working);
        for events in [
            [(3, AgentEvent::Opened), (2, working.clone())],
            [(2, working.clone()), (3, AgentEvent::Opened)],
            [(2, AgentEvent::Opened), (3, working)],
        ] {
            let mut said = vec![(1, AgentEvent::Started)];
            said.extend(events);
            assert_eq!(status(&said).unwrap().0, AgentState::Working, "{said:?}");
        }
        let opened = [(1, AgentEvent::Started), (2, AgentEvent::Opened)];
        assert_eq!(status(&opened), Some((AgentState::Idle, 2)));
    }

    #[test]
    fn what_waits_for_me_and_was_said_before_is_not_said_of_the_agent_too() {
        let waits = AgentEvent::Waits {
            on: BlockedOn::Permission,
        };
        let mut events = vec![
            (1, AgentEvent::Started),
            (2, own(AgentState::Working)),
            (3, of_helper(PERMISSION)),
            (9, waits.clone()),
        ];
        assert_eq!(status(&events), Some((PERMISSION, 3)));
        events.push((10, of_helper(AgentState::Working)));
        // It arrives again, as what is left on disk and what is told do.
        events.push((9, waits.clone()));
        assert_eq!(status(&events), Some((AgentState::Working, 2)));

        events.push((20, waits));
        assert_eq!(status(&events), Some((PERMISSION, 20)));
        events.push((21, own(AgentState::Working)));
        assert_eq!(status(&events), Some((AgentState::Working, 21)));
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

    fn of_two(second: u32, event: AgentEvent) -> AgentReport {
        AgentReport {
            run: AgentRun::new("two"),
            ..report(second, event)
        }
    }

    #[test]
    fn an_agent_whose_start_was_not_kept_counts_once_it_says_something() {
        let ended = after(&[
            (1, AgentEvent::Started),
            (2, own(AgentState::Done)),
            (3, AgentEvent::Ended),
        ]);
        for before in [None, ended] {
            let works = AgentStanding::after(before, of_two(5, own(AgentState::Working))).unwrap();
            assert_eq!(works.run, AgentRun::new("two"));
            assert_eq!(status_of(&works), Some((AgentState::Working, 5)));

            let late = AgentStanding::after(Some(works.clone()), of_two(4, AgentEvent::Started));
            assert_eq!(late, Some(works), "its start changes nothing any more");
        }
        let gone = AgentStanding::after(None, of_two(5, AgentEvent::Ended));
        assert_eq!(gone, None, "one that said nothing leaves nothing");
    }

    #[test]
    fn a_hook_that_comes_after_the_end_of_another_agent_was_before_it_does_not_count() {
        let ended = after(&[(3, AgentEvent::Started), (6, AgentEvent::Ended)]);
        let straggler = of_two(5, own(AgentState::Working));
        assert_eq!(AgentStanding::after(ended.clone(), straggler), ended);
    }

    #[test]
    fn an_agent_that_runs_goes_before_one_that_ended_while_its_start_is_not_kept() {
        let left = after(&[(1, AgentEvent::Started), (3, AgentEvent::Ended)]);
        let held = AgentStanding::after(left.clone(), of_two(4, AgentEvent::Started));
        assert_eq!(AgentStanding::later(held.clone(), left), held);
    }

    #[test]
    fn an_end_that_was_said_goes_before_one_that_was_only_seen() {
        let events = [(1, AgentEvent::Started), (2, own(AgentState::Working))];
        let left = after(&[&events[..], &[(4, AgentEvent::Ended)]].concat());
        for seen in [3, 6] {
            let mut held = after(&events).unwrap();
            held.end(moment(seen));
            let known = AgentStanding::later(Some(held), left.clone()).unwrap();
            assert_eq!(known.ended, Some(order_at(4)), "seen at {seen}");
        }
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
    fn a_turn_that_runs_counts_whoever_else_waits_for_me() {
        let works = |events: &[(u32, AgentEvent)]| after(events).unwrap().works();
        let started = (1, AgentEvent::Started);
        let agent_works = [
            started.clone(),
            (2, own(AgentState::Working)),
            (3, of_helper(PERMISSION)),
        ];
        let mut helper_works = vec![
            started,
            (2, own(AgentState::Working)),
            (3, own(AgentState::Done)),
            (4, of_helper(AgentState::Working)),
        ];

        assert_eq!(status(&agent_works), Some((PERMISSION, 3)));
        assert!(works(&agent_works));
        assert_eq!(status(&helper_works), Some((AgentState::Done, 3)));
        assert!(works(&helper_works));
        helper_works.push((5, of_helper(AgentState::Done)));
        assert!(!works(&helper_works));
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
