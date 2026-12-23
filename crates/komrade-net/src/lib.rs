//! komrade's mesh: the identity of a daemon, the machines it trusts, and
//! pairing two daemons.
//!
//! This is the only crate that knows iroh; nothing of iroh shows in its API.

mod attempts;
mod error;
mod id;
mod identity;
mod machines;
mod mesh;
mod name;
mod pairing;
#[cfg(feature = "testnet")]
mod testnet;
mod ticket;

pub use error::NetError;
pub use id::MachineId;
pub use identity::Identity;
pub use machines::{MachineEntry, Machines};
pub use mesh::{Mesh, MeshOpts};
#[cfg(feature = "testnet")]
pub use testnet::Testnet;
pub use ticket::PairTicket;
