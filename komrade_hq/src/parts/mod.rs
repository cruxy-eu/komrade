//! The parts of the window, each drawn from what the state shows.

mod bits;
mod change;
mod diff;
mod files;
mod hints;
mod inbox;
mod strip;
mod titlebar;

pub(crate) use change::change;
pub(crate) use files::WIDTH as FILES_WIDTH;
pub(crate) use hints::hints;
pub(crate) use inbox::WIDTH as INBOX_WIDTH;
pub(crate) use inbox::inbox;
pub(crate) use strip::strip;
pub(crate) use titlebar::titlebar;
