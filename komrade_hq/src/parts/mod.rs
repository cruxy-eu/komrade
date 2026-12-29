//! The parts of the window that belong to no feature: the top of the window with the switch of factories, the tabs of the
//! main area, the menu of a session, the command palette, the list of every key, and the message at the bottom.

mod agent;
mod drag;
mod factories;
mod keys;
mod message;
mod over;
mod palette;
mod session_menu;
mod tabs;
pub(crate) mod top;

pub(crate) use drag::{Hand, dragged, follow_the_mouse, line};
pub(crate) use factories::{factories, switch};
pub(crate) use keys::keys;
pub(crate) use message::{at_the_bottom, message};
pub(crate) use over::{fitting, over};
pub(crate) use palette::{PalettePane, selected_row};
pub(crate) use session_menu::session_menu;
pub(crate) use tabs::{Beside, RowOfTabs, no_tab, tabs};
