//! The parts of the window that belong to no feature: the top of the window with the switch of factories, the command palette, the list of every
//! key, and the message at the bottom.

mod factories;
mod keys;
mod message;
mod over;
mod palette;
pub(crate) mod top;

pub(crate) use factories::{factories, switch};
pub(crate) use keys::keys;
pub(crate) use message::message;
pub(crate) use over::{fitting, over};
pub(crate) use palette::{PalettePane, selected_row};
