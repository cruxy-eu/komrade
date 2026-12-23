//! The parts of the window that belong to no feature: the title bar, and the bar of hints.

mod hints;
mod titlebar;

pub(crate) use hints::{HINTS_HEIGHT, hints};
pub(crate) use titlebar::{Refresh, titlebar};
