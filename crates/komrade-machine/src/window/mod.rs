//! Session-aware tmux window management.

mod pty;
pub use pty::{WindowAttachPtyError, WindowPtyExt};

use crate::session::Session;
use komrade_tmux::{TmuxError, Window, Windows};

/// Tmux window option key used to associate a tmux window with a komrade session.
pub const TMUX_SESSION_ID_KEY: &str = "@komrade_session";

/// Result of finding or creating a tmux window for a session.
#[derive(Debug)]
pub enum FindOrCreateResult<W> {
    /// An existing window was found.
    Found(W),
    /// A new window was created.
    Created(W),
}

impl<W> FindOrCreateResult<W> {
    /// Unwrap into the inner window regardless of variant.
    pub fn into_window(self) -> W {
        match self {
            Self::Found(w) | Self::Created(w) => w,
        }
    }
}

/// Session-aware wrapper around tmux Windows.
///
/// Provides higher-level window operations:
/// - Finding windows by session ID
/// - Creating windows for sessions
/// - Generating unique window names
#[derive(Debug)]
pub struct SessionWindows<W: Windows> {
    windows: W,
}

impl<W: Windows> SessionWindows<W> {
    /// Create a new SessionWindows.
    pub fn new(windows: W) -> Self {
        Self { windows }
    }

    /// Find a tmux window associated with a session.
    ///
    /// Looks up the window by the `@komrade_session` option value.
    /// Returns `Ok(None)` if no window is found.
    pub fn find_by_session(&self, session_id: &str) -> Result<Option<W::Window>, TmuxError> {
        self.windows.find_by_option(TMUX_SESSION_ID_KEY, session_id)
    }

    /// Create a new tmux window for a session.
    ///
    /// The window name is derived from the session prompt or directory name.
    /// The session ID is stored in the `@komrade_session` window option.
    pub fn create_for_session(&self, session: &Session) -> Result<W::Window, TmuxError> {
        let name = self.get_name_source(session);
        let window = self.windows.create_new(&name, &session.path)?;

        // Store session ID in window option
        if let Err(e) = window.set_option(TMUX_SESSION_ID_KEY, session.id.as_str()) {
            tracing::debug!(
                session_id = %session.id,
                error = %e,
                "Failed to set tmux window option"
            );
        }

        Ok(window)
    }

    /// Find or create a tmux window for a session.
    pub fn find_or_create_for_session(
        &self,
        session: &Session,
    ) -> Result<FindOrCreateResult<W::Window>, TmuxError> {
        if let Some(window) = self.find_by_session(session.id.as_str())? {
            Ok(FindOrCreateResult::Found(window))
        } else {
            let window = self.create_for_session(session)?;
            Ok(FindOrCreateResult::Created(window))
        }
    }

    /// Derive a window name from session prompt, directory name, or short ID.
    fn get_name_source(&self, session: &Session) -> String {
        if !session.prompt.is_empty() {
            session.prompt.clone()
        } else if let Some(dir) = session.dir_name() {
            dir.to_string()
        } else {
            session.short_id().to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Session, SessionId};
    use komrade_tmux::{MockWindow, MockWindows};
    use std::path::PathBuf;

    fn test_session() -> Session {
        Session {
            id: SessionId::from("test-session-id-12345"),
            path: PathBuf::from("/tmp/worktree"),
            branch: "feature/test".to_string(),
            prompt: "test prompt".to_string(),
            created_at: chrono::Utc::now(),
            source_path: None,
            parent: None,
            source_branch: None,
            pty_socket: None,
        }
    }

    #[test]
    fn test_find_by_session_not_found() {
        let ws = MockWindows::new();
        let sw = SessionWindows::new(ws);
        let result = sw.find_by_session("nonexistent").unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_find_by_session_found() {
        let w = MockWindow::new("@1", "dev").with_option(TMUX_SESSION_ID_KEY, "session-123");
        let ws = MockWindows::new().with_window(w);
        let sw = SessionWindows::new(ws);

        let result = sw.find_by_session("session-123").unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap().id().to_string(), "@1");
    }

    #[test]
    fn test_create_for_session_sets_option() {
        let ws = MockWindows::new();
        let sw = SessionWindows::new(ws);
        let session = test_session();

        let window = sw.create_for_session(&session).unwrap();
        // MockWindow.set_option records the call and stores the value
        let opt = window.get_option(TMUX_SESSION_ID_KEY).unwrap();
        assert_eq!(opt, Some(session.id.as_str().to_string()));
    }

    #[test]
    fn test_find_or_create_creates_new() {
        let ws = MockWindows::new();
        let sw = SessionWindows::new(ws);
        let session = test_session();

        let result = sw.find_or_create_for_session(&session).unwrap();
        assert!(matches!(result, FindOrCreateResult::Created(_)));
    }

    #[test]
    fn test_find_or_create_finds_existing() {
        let session = test_session();
        let w = MockWindow::new("@1", "dev").with_option(TMUX_SESSION_ID_KEY, session.id.as_str());
        let ws = MockWindows::new().with_window(w);
        let sw = SessionWindows::new(ws);

        let result = sw.find_or_create_for_session(&session).unwrap();
        assert!(matches!(&result, FindOrCreateResult::Found(_)));
        assert_eq!(result.into_window().id().to_string(), "@1");
    }

    #[test]
    fn test_name_from_prompt() {
        let ws = MockWindows::new();
        let sw = SessionWindows::new(ws);
        let session = test_session();
        let window = sw.create_for_session(&session).unwrap();
        assert_eq!(window.name(), "test prompt");
    }

    #[test]
    fn test_name_from_dir_when_no_prompt() {
        let ws = MockWindows::new();
        let sw = SessionWindows::new(ws);
        let mut session = test_session();
        session.prompt = String::new();
        let window = sw.create_for_session(&session).unwrap();
        assert_eq!(window.name(), "worktree");
    }
}
