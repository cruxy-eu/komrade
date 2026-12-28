//! What a listener narrows the mail to.

use komrade_kernel::{Address, SafehouseId, WorkspaceAddress};

use crate::message::{Holder, Message, Writer};

/// Some of the messages that a daemon keeps.
///
/// Whether it holds a message follows from that message alone, which never changes. So nothing comes into a scope later
/// but new messages, at its end, and whoever saw it up to a position misses nothing by going on from there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Everything,
    /// What I or a session sent and received, whatever they were called then.
    Of(Writer),
    /// What was sent to a workspace, and what its sessions sent and received while they were in it.
    In(WorkspaceAddress),
    /// What was sent from an address and to it, whoever had it then: for one that nobody has any more.
    Called(Address),
    Safehouse(SafehouseId),
}

/// What says which scopes hold a message, without a word of what was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filed {
    pub safehouse: SafehouseId,
    /// What its sender and its recipient were called.
    pub called: [Address; 2],
    /// Who they are.
    pub ends: [Holder; 2],
}

impl From<&Message> for Filed {
    fn from(message: &Message) -> Self {
        Self {
            safehouse: message.safehouse.clone(),
            called: [message.from.clone(), message.to.clone()],
            ends: [Holder::from(&message.by), message.holder.clone()],
        }
    }
}

impl Scope {
    pub fn holds(&self, message: &Filed) -> bool {
        match self {
            Self::Everything => true,
            Self::Of(writer) => message.ends.contains(&writer.into()),
            Self::In(address) => message.called.iter().any(|it| is_in(it, address)),
            Self::Called(address) => message.called.contains(address),
            Self::Safehouse(id) => message.safehouse == *id,
        }
    }
}

fn is_in(called: &Address, address: &WorkspaceAddress) -> bool {
    match called {
        Address::Name { .. } => false,
        Address::Workspace { workspace } | Address::Session { workspace, .. } => {
            workspace == address
        }
    }
}
