//! The sessions of one machine, sans-IO: the core of the feature `sessions`.
//!
//! [`Sessions`] is the state machine: it takes what happened ([`Input`]) and returns what should happen
//! ([`Output`]), and carries none of it out.
//! What opening a session means, matching a loose query to a session ([`SessionMatch`]) and the names of the
//! terminals it hands out ([`TerminalName`]) are decided here.
//! What the agent of a session does is worked out in `komrade_agent_status`, and [`AgentIs`] is what a session makes of it.
//! What proves that a request comes from a session is signed and read by a [`TokenKey`], which a [`TokenKeyStore`] keeps.
//! [`SessionStore`], [`Terminals`] and [`Seat`] are its contracts, which the edge calls: `komrade_archive_sqlite` keeps
//! the records, `komrade_machine` runs the terminals, and the terminal runtime knows where I sit. Behind the feature
//! `memory`, all three live in memory.
//!
//! It reads no file, starts no process, asks no clock and names no tmux.

mod agent_is;
mod contracts;
mod lobby;
mod mains;
mod matcher;
#[cfg(feature = "memory")]
mod memory;
#[cfg(feature = "memory")]
mod memory_seat;
mod owner;
mod place;
mod seat;
mod session;
mod sessions;
mod terminal;
mod token;

pub use agent_is::{AgentIs, UnheardAgent};
pub use contracts::{
    AttachEnd, AttachTerminalError, AttachedTerminal, EndTerminalError, FromTerminal,
    ListTerminalsError, LiveTerminal, ReadTerminalError, RenameTerminalError, ResizeTerminalError,
    Running, RunningError, Runs, SessionStore, SessionStoreError, SessionStores, SetSizingError,
    Sizing, StartTerminal, StartTerminalError, StartedBy, TerminalSize, TerminalWindow, Terminals,
    TokenKeyStore, TokenKeyStoreError, TypeBytesError,
};
pub use komrade_agent_status::{AgentStatusChange, Conversation};
pub use komrade_kernel::{AskedBy, SessionId, SessionName, WorkspaceAddress};
pub use lobby::{Bulletin, Lobby, Shift};
pub use mains::KnownMains;
pub use matcher::SessionMatch;
#[cfg(feature = "memory")]
pub use memory::{
    MemoryAttached, MemorySessionStore, MemoryTerminals, MemoryTokenKeyStore, TerminalCall,
};
#[cfg(feature = "memory")]
pub use memory_seat::{MemorySeat, SeatCall};
pub use owner::Owner;
pub use place::Place;
pub use seat::{Question, QuestionAnswer, Seat, SeatError, SeatName, Show, Sits};
pub use session::{Session, SessionBuilder};
pub use sessions::{
    Answer, Called, Caller, EndAllError, EndSessionError, EndShellsError, EnterLobby,
    FindSessionError, ForgetSessionsError, FoundTerminal, Input, KeepConversationError,
    KeepPlacesError, LiveTerminals, OpenSessionError, OpenShellError, OpenTerminalError, Opened,
    OpenedShell, OrphanSessionError, Output, PlaceNotKept, RefusedRequest, RenameSessionError,
    Request, SessionAddresses, Sessions, SessionsEvent, SetMainSessionError, Sight, StartSession,
    StartSessionError, TerminalState, Ticket,
};
pub use terminal::TerminalName;
pub use token::{TokenKey, TokenRefused, proven_by};
