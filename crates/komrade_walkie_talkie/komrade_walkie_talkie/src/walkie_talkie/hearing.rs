//! What a listener is told of the mail: the messages of a scope one after the other. It changes nothing.

use komrade_kernel::Address;

use super::{Stage, Step, WalkieTalkie, Wanted};
use crate::addresses::{AddressBook, AddressesError, FindAddressError};
use crate::contracts::ScopePage;
use crate::message::{Holder, Writer};
use crate::requests::{Actor, Answer, HearError, HearMail, HeardMail, ToHear};
use crate::scope::Scope;

/// What is listened to.
#[derive(Debug)]
pub(super) struct Hearing {
    scope: Scope,
    /// What whoever it is about is called now.
    address: Option<Address>,
    /// Why nobody has the address now. It may have mail all the same.
    missing: Option<FindAddressError>,
}

impl WalkieTalkie {
    pub(super) fn begin_hear(
        &self,
        actor: Actor,
        addresses: Result<AddressBook, AddressesError>,
        hear: HearMail,
    ) -> Step {
        let hearing = match actor {
            Actor::Me => hearing(addresses, hear.what),
            Actor::Session { .. } => Err(HearError::NotYours),
        };
        match hearing {
            Ok(hearing) => {
                let wanted = Wanted::Page {
                    scope: hearing.scope.clone(),
                    since: hear.since,
                    most: hear.most.min(self.config.heard),
                };
                Step::Load(Box::new(Stage::ToHear(hearing)), wanted)
            }
            Err(error) => Step::done(Answer::Heard(Err(error))),
        }
    }

    pub(super) fn heard(
        &self,
        hearing: Hearing,
        mut page: ScopePage,
    ) -> Result<HeardMail, HearError> {
        if page.newest.is_none() {
            if let Some(error) = hearing.missing {
                return Err(HearError::Address { error });
            }
            if let Scope::Safehouse(safehouse) = hearing.scope {
                return Err(HearError::NoSuchSafehouse { safehouse });
            }
        }
        let mut bytes = 0;
        let fits = page.messages.iter().take_while(|kept| {
            bytes += (kept.message.as_ref()).map_or(0, |it| it.body.as_str().len());
            bytes <= self.config.heard_bytes
        });
        // One is always there, or a long one would hold up all that come after it.
        let fits = fits.count().max(1).min(page.messages.len());
        page.left += page.messages.len() - fits;
        page.messages.truncate(fits);
        Ok(HeardMail {
            scope: hearing.scope,
            address: hearing.address,
            page,
        })
    }
}

fn hearing(
    addresses: Result<AddressBook, AddressesError>,
    what: ToHear,
) -> Result<Hearing, HearError> {
    let (typed, near) = match what {
        ToHear::Address { address, near } => (address, near),
        ToHear::Within(scope) => {
            return Ok(Hearing {
                address: called_now(&scope, addresses.ok().as_ref()),
                scope,
                missing: None,
            });
        }
    };
    let book = addresses.map_err(|error| HearError::AddressesNotKnown {
        reason: error.reason,
    })?;
    let (address, missing) = match book.find(&typed, near.as_ref()) {
        Ok(address) => (address, None),
        Err(
            error @ (FindAddressError::NotKnownNow { .. } | FindAddressError::Ambiguous { .. }),
        ) => {
            return Err(HearError::Address { error });
        }
        Err(error) => match book.in_full(&typed) {
            Some(address) => (address, Some(error)),
            None => return Err(HearError::Address { error }),
        },
    };
    let scope = match (&address, book.holder_at(&address)) {
        (Address::Workspace { workspace }, _) => Scope::In(workspace.clone()),
        (_, Some(Holder::Me)) => Scope::Of(Writer::Me),
        (_, Some(Holder::Session { id })) => Scope::Of(Writer::Session { id }),
        (_, Some(Holder::Workspace { .. }) | None) => Scope::Called(address.clone()),
    };
    Ok(Hearing {
        scope,
        address: Some(address),
        missing,
    })
}

fn called_now(scope: &Scope, book: Option<&AddressBook>) -> Option<Address> {
    match scope {
        Scope::Everything | Scope::Safehouse(_) => None,
        Scope::Of(writer) => book?.address_of(&writer.into()),
        Scope::In(workspace) => Some(Address::Workspace {
            workspace: workspace.clone(),
        }),
        Scope::Called(address) => Some(address.clone()),
    }
}
