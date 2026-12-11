//! Identifiers shared across komrade's layers and wire specs.
//!
//! Only identifiers that more than one district must agree on live here; domain types live with their domain.

mod address;
mod machine;
mod names;
mod repository;
mod session;

pub use address::{Address, AddressError};
pub use machine::{MachineName, MachineNameError};
pub use names::{
    FactoryName, FactoryNameError, KomradeName, KomradeNameError, SessionName, SessionNameError,
    WorkspaceName, WorkspaceNameError,
};
pub use repository::{Repository, RepositoryError};
pub use session::SessionId;
