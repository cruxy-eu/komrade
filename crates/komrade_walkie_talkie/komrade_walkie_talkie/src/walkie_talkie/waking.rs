//! When an agent whose turn is over begins one for its mail.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, SessionAddress, SessionId};

use super::checking::{Looks, looks, mailboxes_of};
use super::delivering::AddressesAsOf;
use super::{LoadedMailbox, Stage, Step, WalkieTalkie, Wanted};
use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::MailOf;
use crate::delivery::{DeliveryError, Given, Moment, Speaks, TakeDelivery};
use crate::message::{Holder, Writer};
use crate::requests::{Actor, Answer};
use crate::waking::{KnownWake, NotWoken, WaitToWake, Waiter, Wake};

#[derive(Debug)]
pub(super) struct Waking {
    wait: WaitToWake,
    addresses: AddressesAsOf,
    session: SessionId,
    address: Address,
    session_address: Option<SessionAddress>,
    holders: Vec<Holder>,
    workspace_not_known: Option<String>,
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
    let session_address = match &actor {
        Actor::Me => None,
        Actor::Session { address, .. } => address.clone(),
    };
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
        session_address,
        holders,
        workspace_not_known,
    };
    Step::Load(Box::new(Stage::ToWake(waking)), Wanted::Mailboxes { of })
}

impl WalkieTalkie {
    /// What is known for `wait`, which the agent of `session` was seen to have begun. Each turn that ends begins another
    /// one, and nothing ends those before it.
    pub fn waits_to_wake(&mut self, session: &SessionId, wait: &WaitToWake) -> KnownWake {
        let waiter = self.waiters.entry(session.clone());
        let waiter = waiter.or_insert_with(|| Waiter::new(wait.clone()));
        if !waiter.is_last(wait) {
            return KnownWake::LetGo;
        }
        match self.nothing_for.contains_key(session) {
            true => KnownWake::Nothing,
            false => KnownWake::NotKnown {
                addresses: self.addresses,
            },
        }
    }

    /// The agents that were told to begin a turn for their mail and for which nobody waits since, as of `now`. Whether one
    /// does nothing, and whether its mail still waits, is not looked at.
    pub fn not_woken(&self, now: DateTime<Utc>) -> Vec<NotWoken> {
        let for_so_long = self.config.delivery.begins_within;
        let waiters = self.waiters.iter();
        let all = waiters.filter_map(|(session, it)| it.not_woken(session, for_so_long, now));
        all.collect()
    }

    /// A hook of the agent of `session` says `take` at `now`, when it `speaks` for that agent.
    pub(super) fn hears(
        &mut self,
        actor: &Actor,
        take: &TakeDelivery,
        speaks: &Speaks,
        now: DateTime<Utc>,
    ) {
        let (Actor::Session { id, .. }, Speaks::ForTheAgent) = (actor, speaks) else {
            return;
        };
        let Some(waiter) = self.waiters.get_mut(id) else {
            return;
        };
        waiter.hears(now);
        match take.moment {
            Moment::Prompt | Moment::ToolBoundary => waiter.began(),
            // It runs next to the one that waits from the end of the same turn, and may be heard after that was answered.
            Moment::TurnEnd => {}
        }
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
            session_address,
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
        let wake = match waiter.filter(|it| it.is_of(&wait)) {
            None => Wake::LetGo,
            Some(waiter) => match waiter.wakes(&wakes, limits, now) {
                true => {
                    if let Some(address) = session_address {
                        waiter.leaves(address, now);
                    }
                    Wake::Now { address }
                }
                false => Wake::NotYet,
            },
        };
        Step::done(Answer::Woken(Ok(wake)))
    }
}
