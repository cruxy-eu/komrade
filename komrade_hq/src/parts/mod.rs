//! The parts of the window that belong to no feature: the title bar, and the bar of hints.

mod hints;
mod titlebar;

pub(crate) use hints::hints;
pub(crate) use titlebar::{Refresh, titlebar};
