//! The parts of the window that belong to no feature: the title bar with the switch of factories, the command palette, and the list of every key.

mod factories;
mod keys;
mod over;
mod palette;
mod titlebar;

pub(crate) use factories::{factories, switch};
pub(crate) use keys::keys;
pub(crate) use over::{fitting, over};
pub(crate) use palette::{PalettePane, selected_row};
pub(crate) use titlebar::titlebar;
