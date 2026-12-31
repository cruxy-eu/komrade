use komrade_kernel::SessionId;

/// Who does something, as it was proven, and who coordinates a mission.
///
/// A session is known by its ID and not by its address, which changes with its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    Me,
    Session { id: SessionId },
}
