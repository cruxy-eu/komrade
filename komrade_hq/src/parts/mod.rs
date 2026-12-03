//! The parts of the window, each drawn from what the state shows.

mod bits;
mod hints;
mod inbox;
mod strip;
mod titlebar;
mod work;

pub(crate) use hints::hints;
pub(crate) use inbox::inbox;
pub(crate) use strip::strip;
pub(crate) use titlebar::titlebar;
pub(crate) use work::work;
