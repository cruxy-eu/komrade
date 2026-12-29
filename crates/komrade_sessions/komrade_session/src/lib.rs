//! The sessions of one machine, sans-IO: the core of the feature `sessions`.
//!
//! [`Sessions`] is the state machine: it takes what happened ([`Input`]) and returns what should happen
//! ([`Output`]), and carries none of it out.
//! What opening a session means, matching a loose query to a session ([`SessionMatch`]) and the names of the
//! terminals it hands out ([`TerminalName`]) are decided here.
//! What the agent of a session does follows from what its hooks report: [`AgentStanding`].
//! What proves that a request comes from a session is signed and read by a [`TokenKey`], which a [`TokenKeyStore`] keeps.
//! [`SessionStore`] and [`Terminals`] are its contracts, which the edge calls: `komrade_archive_sqlite` keeps
//! the records, and `komrade_machine` runs the terminals. Behind the feature `memory`, both live in memory.
//!
//! It reads no file, starts no process, asks no clock and names no tmux.

mod agent;
mod contracts;
mod lobby;
mod matcher;
#[cfg(feature = "memory")]
mod memory;
mod owner;
mod place;
mod session;
mod sessions;
mod terminal;
mod token;

pub use agent::{
    AgentIs, AgentReport, AgentRun, AgentStanding, AgentStatus, AgentStatusChange, Asked,
    Conversation, HelperBlocked, HelperStanding, Moment,
};
pub use contracts::{
    AnnounceError, AttachEnd, AttachTerminalError, AttachedTerminal, EndTerminalError,
    FromTerminal, ListTerminalsError, LiveTerminal, ReadTerminalError, RenameTerminalError,
    ResizeTerminalError, Runs, SendClientsError, SessionStore, SessionStoreError, SessionStores,
    SetSizingError, Show, ShowTerminalError, Sizing, StartTerminal, StartTerminalError, StartedBy,
    TerminalSize, TerminalWindow, Terminals, TokenKeyStore, TokenKeyStoreError, TypeBytesError,
};
pub use komrade_kernel::{SessionId, SessionName, WorkspaceAddress};
pub use lobby::{Bulletin, Lobby, Shift};
pub use matcher::SessionMatch;
#[cfg(feature = "memory")]
pub use memory::{
    MemoryAttached, MemorySessionStore, MemoryTerminals, MemoryTokenKeyStore, TerminalCall,
};
pub use owner::Owner;
pub use place::Place;
pub use session::{Session, SessionBuilder};
pub use sessions::{
    Answer, Called, Caller, EndAllError, EndSessionError, EndShellsError, EnterLobby,
    FindSessionError, ForgetSessionsError, FoundTerminal, Input, KeepConversationError,
    KeepPlacesError, LiveTerminals, OpenSessionError, OpenShellError, OpenTerminalError, Opened,
    OpenedShell, OrphanSessionError, Output, PlaceNotKept, RefusedRequest, RenameSessionError,
    Request, SessionAddresses, Sessions, SessionsEvent, Sight, StartSession, StartSessionError,
    TerminalState, Ticket,
};
pub use terminal::{ClientName, TerminalName};
pub use token::{TokenKey, TokenRefused, proven_by};
