//! The parts of the window that belong to no feature: the title bar, the command palette, and the list of every key.

mod keys;
mod over;
mod palette;
mod titlebar;

pub(crate) use keys::keys;
pub(crate) use over::{fitting, over};
pub(crate) use palette::{PalettePane, selected_row};
pub(crate) use titlebar::titlebar;
