use crate::{SessionAddress, SessionId};

/// Who asked for something that was done.
///
/// A core gets it with a request, and says it again in the event that the request leads to. It comes from the proof that a
/// request came with, and never from what the request says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedBy {
    /// The user of this machine.
    Me,
    Session {
        id: SessionId,
        /// The address that it had then: none in no workspace. In a box, because every event carries one of these.
        address: Option<Box<SessionAddress>>,
    },
    /// The daemon did it by itself.
    Nobody,
}
