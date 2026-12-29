//! When an agent whose turn is over begins one for its mail.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, SessionId};

use super::checking::{Looks, looks, mailboxes_of};
use super::delivering::AddressesAsOf;
use super::{LoadedMailbox, Stage, Step, WalkieTalkie, Wanted};
use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::MailOf;
use crate::delivery::{DeliveryError, Given, Moment, Speaks, TakeDelivery};
use crate::message::{Holder, Writer};
use crate::requests::{Actor, Answer};
use crate::waking::{KnownWake, WaitToWake, Waiter, Wake};

#[derive(Debug)]
pub(super) struct Waking {
    wait: WaitToWake,
    addresses: AddressesAsOf,
    session: SessionId,
    address: Address,
    holders: Vec<Holder>,
    workspace_not_known: Option<String>,
}

fn refused(error: DeliveryError) -> Step {
    Step::done(Answer::Woken(Err(error)))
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

    /// A hook of the agent of `session` says `take`, when it `speaks` for that agent.
    pub(super) fn hears(&mut self, actor: &Actor, take: &TakeDelivery, speaks: &Speaks) {
        let (Actor::Session { id, .. }, Speaks::ForTheAgent) = (actor, speaks) else {
            return;
        };
        match take.moment {
            Moment::Prompt | Moment::ToolBoundary => {
                if let Some(waiter) = self.waiters.get_mut(id) {
                    waiter.began();
                }
            }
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
