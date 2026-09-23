use std::{fmt::Display, str::FromStr};

use crate::prelude::*;

mod context;
pub use context::{Context, MockContext, TmuxContext};

mod tmux_window;
pub use tmux_window::TmuxWindow;

mod tmux_windows;
pub use tmux_windows::TmuxWindows;

pub mod mock;
pub use mock::{MockCall, MockWindow, MockWindows};

pub trait Window {
    fn id(&self) -> &WindowId;
    fn name(&self) -> &str;
    fn index(&self) -> usize;
    fn select(&self) -> Result<(), TmuxError>;
    fn rename(&self, new_name: &str) -> Result<(), TmuxError>;
    fn kill(&self) -> Result<(), TmuxError>;
    fn send_keys(&self, keys: &str) -> Result<(), TmuxError>;
    fn get_option(&self, option: &str) -> Result<Option<String>, TmuxError>;
    fn set_option(&self, option: &str, value: &str) -> Result<(), TmuxError>;
}

pub trait Windows {
    type Window: Window;

    fn create_new<P: AsRef<std::path::Path>>(
        &self,
        name: &str,
        path: P,
    ) -> Result<Self::Window, TmuxError>;
    fn find_by_id(&self, id: WindowId) -> Result<Option<Self::Window>, TmuxError>;
    fn find_by_option(&self, key: &str, value: &str) -> Result<Option<Self::Window>, TmuxError>;
    fn list_windows(&self) -> Result<Vec<Self::Window>, TmuxError>;
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct WindowId {
    id: String,
}

impl WindowId {
    pub fn new(id: &str) -> Result<Self, TmuxError> {
        let id = id.trim().to_string();
        if id.is_empty() {
            return Err(TmuxError::InvalidWindowId(
                "Window ID cannot be empty".to_string(),
            ));
        }

        if id.len() > 32 {
            return Err(TmuxError::InvalidWindowId(
                "Window ID must be between 1 and 32 characters".to_string(),
            ));
        }

        Ok(WindowId { id })
    }
}

impl From<&str> for WindowId {
    fn from(s: &str) -> Self {
        Self::new(s).expect("invalid window ID")
    }
}

impl FromStr for WindowId {
    type Err = TmuxError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

impl Display for WindowId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.id)
    }
}

impl std::fmt::Debug for WindowId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.id)
    }
}
