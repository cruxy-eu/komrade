//! The machines that this one is paired with, over the mesh: what the fleet says of them, and the contract that pairs.
//!
//! Trust goes one way: adding a machine lets the one that adds reach the one that is added, and not the other way.
//! The machines here are not in the fleet directory, so none of them is the hub of a factory.

use std::fmt;
use std::time::Duration;

use komrade_kernel::MachineName;

/// How this machine stands on the mesh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeshState {
    /// It is on the mesh as `id`, and knows `machines`.
    Joined {
        id: String,
        machines: Vec<PairedMachine>,
    },
    /// It is not, so it pairs with no machine and reaches none.
    Off(OffMesh),
}

/// Why this machine is not on the mesh.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OffMesh {
    #[error(
        "this daemon is local: set `relay_url` in [daemon] and start it again to connect machines"
    )]
    Local,
    #[error("this daemon is still joining the mesh")]
    Joining,
    /// It runs without the mesh until it is started again.
    #[error("this daemon could not join the mesh: {reason}")]
    NotJoined { reason: String },
}

/// A machine that this one added, that added this one, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedMachine {
    /// What it is called on this machine.
    pub name: MachineName,
    /// Its public key, which is what tells it from any other.
    pub id: String,
    /// This machine added it, and may reach it.
    pub outbound: bool,
    /// It added this machine, and may connect here.
    pub inbound: bool,
}

/// Whether a machine answered when it was asked just now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Answers,
    Silent,
    /// This machine did not add it, so it may not ask.
    NotAsked,
}

/// The text that lets one machine pair with the one that handed it out, once. Whoever has it can.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingTicket(String);

impl PairingTicket {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Without its text, which is a secret, so that no log holds it.
impl fmt::Debug for PairingTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PairingTicket(..)")
    }
}

/// A ticket that was handed out, and how long it pairs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    pub ticket: PairingTicket,
    pub lasts: Duration,
}

/// The pairing of this machine with others.
pub trait Pairing: Send + Sync {
    /// How this machine stands on the mesh now.
    fn state(&self) -> impl Future<Output = MeshState> + Send;

    /// How it stands once that is another state than `seen`, which may be at once.
    ///
    /// A machine that is being added is in it from when it is asked, and is gone again when it does not pair.
    fn state_after(&self, seen: &MeshState) -> impl Future<Output = MeshState> + Send;

    /// Hands out a ticket that one other machine can pair with. The one before it no longer pairs.
    fn invite(&self) -> impl Future<Output = Result<Invitation, PairMachineError>> + Send;

    /// Pairs with the machine that handed out `ticket`, and knows it as `name` from then on.
    /// This machine reaches it, and does not let it in.
    fn add(
        &self,
        name: &MachineName,
        ticket: &PairingTicket,
    ) -> impl Future<Output = Result<PairedMachine, AddMachineError>> + Send;

    /// Every machine that this one knows, each asked whether it is there when this one may ask.
    fn list(
        &self,
    ) -> impl Future<Output = Result<Vec<(PairedMachine, Reach)>, ListMachinesError>> + Send;

    /// Forgets the machine called `name`, which may not connect here any longer, and returns it as it was.
    fn remove(
        &self,
        name: &MachineName,
    ) -> impl Future<Output = Result<PairedMachine, RemoveMachineError>> + Send;
}

/// Why no ticket was handed out.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PairMachineError {
    #[error("{error}")]
    OffMesh { error: OffMesh },
    /// No other machine would find this one.
    #[error("the relay did not answer, so no other machine can reach this one")]
    RelaySilent,
}

/// Why a machine was not added. Nothing changed then.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddMachineError {
    #[error("{error}")]
    OffMesh { error: OffMesh },
    #[error("this is not a komrade pairing ticket")]
    NotATicket,
    #[error("this ticket is this machine's own")]
    OwnTicket,
    #[error("a machine named `{name}` already exists")]
    NameTaken { name: MachineName },
    #[error("the machine did not answer in time; asking again with the same ticket is safe")]
    Unreachable,
    /// The ticket was used, or is too old, or the machine could not keep this one.
    #[error("the machine refused to pair: {reason}")]
    Refused { reason: String },
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
}

/// Why the machines were not listed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListMachinesError {
    #[error("{error}")]
    OffMesh { error: OffMesh },
    /// Nobody is let in while that is so.
    #[error("the machines that this one knows cannot be read: {reason}")]
    Unreadable { reason: String },
}

/// Why a machine was not removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoveMachineError {
    #[error("{error}")]
    OffMesh { error: OffMesh },
    #[error("no machine named `{name}`")]
    UnknownMachine { name: MachineName },
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
}
