//! Tmux integration for komrade.

pub mod config;
pub use crate::config::TmuxConfig;
pub mod pty;
pub use pty::{PopupAnswer, TmuxPty, TmuxPtyBackend, TmuxSession, TmuxSessionWindow};
pub mod window;
pub use window::{
    Context, MockCall, MockContext, MockWindow, MockWindows, TmuxContext, TmuxWindow, TmuxWindows,
    Window, WindowId, Windows,
};
pub mod client;
pub mod prelude;
pub use client::Client;

#[derive(thiserror::Error, Debug)]
pub enum TmuxError {
    #[error("Failed to execute tmux command: {0}")]
    CommandError(String),
    #[error("tmux is not available")]
    NotAvailable,
    #[error("Not inside a tmux session")]
    NotInsideTmux,
    #[error("Failed to parse layout: {0}")]
    LayoutError(#[from] komrade_tmux_layout::LayoutError),
    #[error("Failed to read layout file: {0}")]
    LayoutFileError(String),
    #[error("Invalid window ID: {0}")]
    InvalidWindowId(String),
    #[error("{0}")]
    IoError(#[from] std::io::Error),
    #[error("Command failed")]
    CommandFailed,
}
