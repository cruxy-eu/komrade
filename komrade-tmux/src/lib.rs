pub mod config;
pub mod window;

pub use config::TmuxConfig;
pub use window::{
    TmuxError, TmuxWindow, Window, generate_window_name, list_windows, set_window_option,
};
