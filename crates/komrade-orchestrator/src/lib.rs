//! The orchestrator: makes machines run what the board asks for.
//!
//! It is a controller in the Kubernetes sense. Each pass compares an issue
//! (the desired state, on the board) with the windows of its session (the
//! actual state, on a machine) and takes at most one [`Step`] to close the gap.
//! Passes are level-triggered, so running one again is always safe.
//!
//! Each issue gets one session, owned by `issue/<n>`, with one window per
//! phase it runs. The orchestrator changes issues only through the board's
//! commands, and reaches machines only through its [`Machines`] port.

mod agents;
mod command;
mod decide;
mod machines;
mod nudge;
mod orchestrator;

pub use agents::{AgentCatalog, Agents, HasAgents};
pub use decide::{Step, Transition, decide};
pub use machines::{HasMachines, MachineError, Machines, Window, WindowState};
pub use nudge::Nudge;
pub use orchestrator::{Orchestrator, ReconcileError, owner};
