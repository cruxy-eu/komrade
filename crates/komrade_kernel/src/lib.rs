//! Identifiers shared across komrade's layers and wire specs.
//!
//! Only identifiers that more than one district must agree on live here; domain types live with their domain.

mod address;
mod asked_by;
mod branch;
mod commit;
mod forge_host;
mod item_reference;
mod journal;
mod machine;
mod message;
mod named_repository;
mod names;
mod orchestration;
mod question;
mod remote_url;
mod repository;
mod request;
mod session;
mod ticket;

pub use address::{Address, AddressError, SessionAddress, WorkspaceAddress};
pub use asked_by::AskedBy;
pub use branch::{BranchName, BranchNameError};
pub use commit::{CommitId, CommitIdError};
pub use forge_host::{ForgeHost, ForgeHostError};
pub use item_reference::{ItemNumber, ItemNumberError, ItemReference, ItemReferenceError};
pub use journal::{EntryId, EntryIdError, JournalId, JournalIdError};
pub use machine::{MachineName, MachineNameError};
pub use message::{
    MailMark, MailMarkError, MessageId, MessageIdError, SafehouseId, SafehouseIdError,
};
pub use named_repository::{NamedRepository, NamedRepositoryError};
pub use names::{
    FactoryName, FactoryNameError, FolderName, FolderNameError, KomradeName, KomradeNameError,
    ProjectName, ProjectNameError, RepositoryCode, RepositoryCodeError, SessionName,
    SessionNameError, WorkspaceName, WorkspaceNameError,
};
pub use orchestration::{
    DispatchId, DispatchIdError, GateId, GateIdError, MissionId, MissionIdError, TaskId,
    TaskIdError,
};
pub use question::{QuestionId, QuestionIdError};
pub use remote_url::{RemoteUrl, RemoteUrlError};
pub use repository::{Repository, RepositoryError};
pub use request::{RequestId, RequestIdError};
pub use session::SessionId;
pub use ticket::{TicketKey, TicketKeyError};
