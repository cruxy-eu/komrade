//! When an agent whose turn is over begins one for its mail.

use std::collections::BTreeSet;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{Address, SessionId};

use super::checking::{Looks, looks, mailboxes_of};
use super::delivering::AddressesAsOf;
use super::{LoadedMailbox, Output, Stage, Step, WalkieTalkie, Wanted};
use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::MailOf;
use crate::delivery::{DeliveryError, Given, Moment, Speaks, TakeDelivery};
use crate::events::WalkieTalkieEvent;
use crate::message::{Holder, Writer};
use crate::requests::{Actor, Answer};
use crate::waking::{KnownWake, Resting, Rests, WaitToWake, Waiter, Wake};

#[derive(Debug)]
pub(super) struct Waking {
    wait: WaitToWake,
    addresses: AddressesAsOf,
    session: SessionId,
    address: Address,
    holders: Vec<Holder>,
    workspace_not_known: Option<String>,
}

/// What the two clocks of the daemon say of the sleeps of its machine.
#[derive(Debug, Default)]
pub(super) struct Sleeps {
    /// When the daemon would have started if the machine had never slept, as of the last look. It is later after a sleep.
    started: Option<DateTime<Utc>>,
    /// When it was seen last that the machine had slept.
    seen_at: Option<DateTime<Utc>>,
}

impl Sleeps {
    /// The two clocks are not read at one moment, so they differ by a little each time.
    const SHORTEST: TimeDelta = TimeDelta::seconds(1);

    /// The daemon is `up_for` so long at `now`, by a clock that stands still in sleep.
    fn look(&mut self, up_for: TimeDelta, now: DateTime<Utc>) {
        let started = now.checked_sub_signed(up_for);
        let before = std::mem::replace(&mut self.started, started);
        // The clock was ahead then, and was set back since.
        self.seen_at = self.seen_at.filter(|at| *at <= now);
        if let (Some(before), Some(started)) = (before, started)
            && started.signed_duration_since(before) >= Self::SHORTEST
        {
            self.seen_at = Some(now);
        }
    }
}

fn refused(error: DeliveryError) -> Step {
    Step::done(Answer::Woken(Err(error)))
}

/// Whether mail that is worth a turn waits for `actor`.
pub(super) fn begin_whether_it_is_worth_a_turn(
    actor: &Actor,
    addresses: Result<AddressBook, AddressesError>,
) -> Step {
    match looks(actor, addresses) {
        Ok(Looks { by, holders, .. }) => {
            let of = MailOf::Holders(holders);
            Step::Load(Box::new(Stage::ToWeigh { by }), Wanted::Mailboxes { of })
        }
        Err(error) => Step::done(Answer::IsWorthATurn(Err(error))),
    }
}

/// What the agent was handed counts too, until it went on with it: the turn in which it was may have failed.
pub(super) fn weighed(by: &Writer, loaded: Vec<LoadedMailbox>) -> Step {
    let is_worth_it = mailboxes_of(by, loaded).map(|(it, _)| !it.unread_that_wakes().is_empty());
    Step::done(Answer::IsWorthATurn(is_worth_it))
}

pub(super) fn begin_waking(
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    wait: WaitToWake,
    as_of: AddressesAsOf,
) -> Step {
    let looks = match looks(&actor, addresses) {
        Ok(looks) => looks,
        Err(error) => return refused(DeliveryError::Mail { error }),
    };
    let Looks {
        address,
        by,
        holders,
        workspace_not_known,
        ..
    } = looks;
    let Writer::Session { id: session } = by else {
        return refused(DeliveryError::NotASession);
    };
    let of = MailOf::Holders(holders.clone());
    let waking = Waking {
        wait,
        addresses: as_of,
        session,
        address,
        holders,
        workspace_not_known,
    };
    Step::Load(Box::new(Stage::ToWake(waking)), Wanted::Mailboxes { of })
}

impl WalkieTalkie {
    /// What is known for `wait`, whose agent `rests` or not in `session`. Each turn that ends begins another one, and
    /// nothing ends those before it.
    pub(super) fn waits_to_wake(
        &mut self,
        session: &SessionId,
        wait: &WaitToWake,
        rests: Rests,
        now: DateTime<Utc>,
    ) -> KnownWake {
        // Before anything is noted: what an agent runs would take the place of the one that waits for the agent.
        let is_at_rest = match rests {
            Rests::Yes => true,
            Rests::No => false,
            Rests::ForAnother => return KnownWake::Known(Err(DeliveryError::NotItsAgent)),
            Rests::NotKnown { reason } => {
                return KnownWake::Known(Err(DeliveryError::AgentNotKnown { reason }));
            }
        };
        let waiter = self.waiters.entry(session.clone());
        let waiter = waiter.or_insert_with(|| Waiter::new(wait.clone(), now));
        if !waiter.is_last(wait, now) {
            return KnownWake::Known(Ok(Wake::LetGo));
        }
        if !is_at_rest || self.nothing_for.contains_key(session) {
            return KnownWake::Known(Ok(Wake::NotYet));
        }
        KnownWake::NotKnown {
            addresses: self.addresses,
        }
    }

    /// Those of the `resting` agents that cannot be woken, each with since when: nobody asked for it to wake, and nothing was
    /// heard of it. Claude Code did not begin the turn that it was told to, or a turn failed, after which nobody waits. The
    /// daemon is `up_for` so long. Nobody could ask while the machine slept, so whoever waits has its time once more after
    /// that. Whether mail waits for them is not looked at.
    pub(super) fn cannot_be_woken(
        &mut self,
        resting: Vec<Resting>,
        up_for: TimeDelta,
        now: DateTime<Utc>,
    ) -> Vec<(Resting, DateTime<Utc>)> {
        let silent_for = self.config.delivery.asks_within;
        let before = std::mem::take(&mut self.cannot_be_woken);
        self.sleeps.look(up_for, now);
        // Whoever waits asks a daemon that just started once more.
        if up_for < silent_for {
            return Vec::new();
        }
        let since = |agent: &Resting| {
            let waiter = self.waiters.get(&agent.session);
            let asked = waiter.and_then(|it| it.asked_for(agent));
            let last = asked.max(self.heard.get(&agent.session).copied());
            // That I look at its session makes the agent rest anew, and changes nothing here.
            let known = before.get(&agent.session).copied();
            if known.is_some_and(|since| last.is_none_or(|last| last <= since)) {
                return known;
            }
            let last = last.map_or(agent.since, |last| last.max(agent.since));
            let silent_since = self.sleeps.seen_at.map_or(last, |woke| woke.max(last));
            (now.signed_duration_since(silent_since) >= silent_for).then_some(last)
        };
        let all = resting.into_iter();
        let all: Vec<_> = all.filter_map(|it| since(&it).map(|at| (it, at))).collect();
        let sessions = all.iter().map(|(it, at)| (it.session.clone(), *at));
        self.cannot_be_woken = sessions.collect();
        all
    }

    /// A hook of the agent of `session` says `take` at `now`, when it `speaks` for that agent.
    pub(super) fn hears(
        &mut self,
        actor: &Actor,
        take: &TakeDelivery,
        speaks: &Speaks,
        now: DateTime<Utc>,
    ) -> Option<Output> {
        let (Actor::Session { id, .. }, Speaks::ForTheAgent) = (actor, speaks) else {
            return None;
        };
        self.heard.insert(id.clone(), now);
        match take.moment {
            Moment::Prompt | Moment::ToolBoundary => {
                if let Some(waiter) = self.waiters.get_mut(id) {
                    waiter.began();
                }
            }
            // It runs next to the one that waits from the end of the same turn, and may be heard after that was answered.
            Moment::TurnEnd => {}
        }
        self.cannot_be_woken.remove(id)?;
        let session = id.clone();
        Some(Output::Event(WalkieTalkieEvent::AgentWentOn { session }))
    }

    pub(super) fn wake(
        &mut self,
        waking: Waking,
        loaded: Vec<LoadedMailbox>,
        now: DateTime<Utc>,
    ) -> Step {
        let Waking {
            wait,
            addresses,
            session,
            address,
            holders,
            workspace_not_known,
        } = waking;
        let by = Writer::Session {
            id: session.clone(),
        };
        let (mailboxes, not_read) = match mailboxes_of(&by, loaded) {
            Ok(mailboxes) => mailboxes,
            Err(error) => return refused(DeliveryError::Mail { error }),
        };
        if mailboxes.unread().is_empty() && not_read.or(workspace_not_known).is_none() {
            self.remember_nothing_for(&session, holders, addresses);
        }
        let given = self.given.get(&session);
        let mut wakes: BTreeSet<_> = mailboxes.unread_that_wakes();
        // It has these in front of it, though the hook that would have said that it went on was not heard.
        wakes.retain(|id| !given.is_some_and(|given: &Given| given.was_printed(id)));
        let limits = &self.config.delivery;
        let waiter = self.waiters.get_mut(&session);
        // One that began later may have come while this was read.
        let waiter = waiter.filter(|it| it.is_of(&wait));
        let wake = match waiter.map(|it| it.wakes(&wakes, limits, now)) {
            None => Wake::LetGo,
            Some(true) => Wake::Now { address },
            Some(false) => Wake::NotYet,
        };
        Step::done(Answer::Woken(Ok(wake)))
    }
}
