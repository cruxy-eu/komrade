//! The machines that the daemon's one is paired with, over the mesh: how it stands there, and the operations that
//! pair, add, list and remove one.
//!
//! Trust goes one way: adding a machine lets the one that adds reach the one that is added, and not the other way.

use std::fmt;

use komrade_control_api::Operation;
use komrade_kernel::MachineName;
use serde::{Deserialize, Serialize};

use crate::Fleet;

/// How the machine of the daemon stands on the mesh.
///
/// `{ "state": "joined", "id": "3f…", "machines": […] }`, `{ "state": "local" }`, `{ "state": "joining" }` or
/// `{ "state": "not-joined", "reason": "…" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Mesh {
    /// It is on the mesh, with the public key `id`, and knows `machines`. A machine that is being added is among
    /// them from when it is asked, and is gone again when it does not pair.
    Joined {
        id: String,
        machines: Vec<PairedMachine>,
    },
    /// The daemon has no relay, so it connects to no machine and none connects to it.
    Local,
    /// It is joining, and serves everything else already.
    Joining,
    /// It could not join, and runs without the mesh until it is started again.
    NotJoined { reason: String },
}

/// Why the daemon is not on the mesh, so it pairs with no machine. It is written as [`Mesh`] is.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum OffMesh {
    #[error(
        "this daemon is local: set `relay_url` in [daemon] and start it again to connect machines"
    )]
    Local,
    #[error("this daemon is still joining the mesh")]
    Joining,
    #[error("this daemon could not join the mesh: {reason}")]
    NotJoined { reason: String },
}

/// A machine that the daemon's one added, that added it, or both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedMachine {
    /// What it is called on the machine of the daemon.
    pub name: MachineName,
    /// Its public key.
    pub id: String,
    /// The daemon's machine added it, and may reach it.
    pub outbound: bool,
    /// It added the daemon's machine, and may connect to it.
    pub inbound: bool,
}

/// A machine with whether it answered when it was asked just now.
///
/// `{ "name": "devbox", "id": "3f…", "outbound": true, "inbound": false, "reach": "answers" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedMachine {
    #[serde(flatten)]
    pub machine: PairedMachine,
    pub reach: Reach,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reach {
    Answers,
    Silent,
    /// The daemon's machine did not add it, so it may not ask.
    NotAsked,
}

/// The text that lets one machine pair with the one that handed it out, once. Whoever has it can.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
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

/// `pair-machine`: hand out a ticket, which another machine is added with. The one before it no longer pairs.
/// Answered with the [`Invitation`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairMachine {}

/// A ticket that was handed out: `{ "ticket": "komrade…", "expires_in_secs": 600 }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    pub ticket: PairingTicket,
    pub expires_in_secs: u64,
}

impl Operation for PairMachine {
    type Feature = Fleet;
    const NAME: &'static str = "pair-machine";
    type Answer = Invitation;
    type Error = PairMachineError;
}

/// `add-machine`: pair with the machine that handed out `ticket`, and know it as `name`. The daemon's machine reaches
/// it from then on, and does not let it in. Answered with the machine.
///
/// `{ "operation": "add-machine", "name": "devbox", "ticket": "komrade…" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddMachine {
    pub name: MachineName,
    pub ticket: PairingTicket,
}

impl Operation for AddMachine {
    type Feature = Fleet;
    const NAME: &'static str = "add-machine";
    type Answer = PairedMachine;
    type Error = AddMachineError;
}

/// `list-machines`: every machine that the daemon's one knows, each asked now whether it is there. The live state has
/// the same machines, and never says whether one answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMachines {}

impl Operation for ListMachines {
    type Feature = Fleet;
    const NAME: &'static str = "list-machines";
    type Answer = Vec<ListedMachine>;
    type Error = ListMachinesError;
}

/// `remove-machine`: forget a machine, which may not connect any longer. Answered with the machine as it was.
///
/// `{ "operation": "remove-machine", "name": "devbox" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveMachine {
    pub name: MachineName,
}

impl Operation for RemoveMachine {
    type Feature = Fleet;
    const NAME: &'static str = "remove-machine";
    type Answer = PairedMachine;
    type Error = RemoveMachineError;
}

/// Why no ticket was handed out.
///
/// With `serde`: `{ "error": "off-mesh", "mesh": { "state": "local" } }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum PairMachineError {
    #[error("{error}")]
    OffMesh {
        #[serde(rename = "mesh")]
        error: OffMesh,
    },
    /// No other machine would find the daemon's one.
    #[error("the relay did not answer, so no other machine can reach this one")]
    RelaySilent,
}

/// Why a machine was not added. Nothing changed then.
///
/// With `serde`: `{ "error": "name-taken", "name": "devbox" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum AddMachineError {
    #[error("{error}")]
    OffMesh {
        #[serde(rename = "mesh")]
        error: OffMesh,
    },
    #[error("this is not a komrade pairing ticket")]
    NotATicket,
    #[error("this ticket is this machine's own")]
    OwnTicket,
    #[error("a machine named `{name}` already exists")]
    NameTaken { name: MachineName },
    #[error("the machine did not answer in time; asking again with the same ticket is safe")]
    Unreachable,
    /// The ticket was used, or is too old, or the machine could not keep the daemon's one.
    #[error("the machine refused to pair: {reason}")]
    Refused { reason: String },
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
}

/// Why the machines were not listed.
///
/// With `serde`: `{ "error": "off-mesh", "mesh": { "state": "joining" } }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ListMachinesError {
    #[error("{error}")]
    OffMesh {
        #[serde(rename = "mesh")]
        error: OffMesh,
    },
    /// Nobody is let in while that is so.
    #[error("the machines that this one knows cannot be read: {reason}")]
    Unreadable { reason: String },
}

/// Why a machine was not removed.
///
/// With `serde`: `{ "error": "unknown-machine", "name": "devbox" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum RemoveMachineError {
    #[error("{error}")]
    OffMesh {
        #[serde(rename = "mesh")]
        error: OffMesh,
    },
    #[error("no machine named `{name}`")]
    UnknownMachine { name: MachineName },
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
}
