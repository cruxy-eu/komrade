//! The workflow domain, as seen by the console: the api-spec wire types.
//!
//! The kanban board renders each phase as a lane; a phase is a domain concept
//! independent of any view. The console consumes the wire projection.

pub mod states;

pub use komrade_api_client::{
    PhaseActionDto as PhaseAction, PhaseId, PhaseView as Phase, WorkflowView as Workflow,
};
