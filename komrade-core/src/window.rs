//! TmuxManager for orchestrating tmux window management.

use crate::config::Config;
use crate::session::Session;
use komrade_tmux::{
    TmuxBackend, TmuxConfig, TmuxError, TmuxWindow, create_window, create_window_with_layout,
    generate_window_name, load_layout,
};
use std::path::PathBuf;
use std::sync::Arc;

/// Tmux window option key used to associate a tmux window with a komrade session.
pub const TMUX_SESSION_ID_KEY: &str = "@komrade_session";

/// Client for session window operations.
///
/// Orchestrates higher-level window management including:
/// - Finding windows by session ID
/// - Creating windows for sessions
/// - Generating unique window names
///
/// If you have a SessionWindows instance, tmux is available.
#[derive(Debug)]
pub struct SessionWindows<B: TmuxBackend> {
    backend: B,
    config: TmuxConfig,
    config_dir: Option<PathBuf>,
}

impl<B: TmuxBackend> SessionWindows<B> {
    /// Open SessionWindows.
    ///
    /// Returns `Err(TmuxError::NotInsideTmux)` if not running inside a tmux session.
    /// Returns `Err(TmuxError::NotAvailable)` if tmux is not available.
    pub fn open(
        backend: B,
        config: TmuxConfig,
        config_dir: Option<PathBuf>,
    ) -> Result<Self, TmuxError> {
        // Check if we're inside tmux via environment variable
        if std::env::var("TMUX").is_err() {
            return Err(TmuxError::NotInsideTmux);
        }
        // Check if tmux command is available
        if !backend.is_available() {
            return Err(TmuxError::NotAvailable);
        }

        Ok(Self {
            backend,
            config,
            config_dir,
        })
    }

    /// Find a tmux window associated with a session.
    ///
    /// Returns `Ok(None)` if no window is found for the session.
    pub fn find_by_session(&self, session_id: &str) -> Result<Option<TmuxWindow>, TmuxError> {
        let window = self.backend.find_by(TMUX_SESSION_ID_KEY, session_id)?;
    }

    /// Create a new tmux window for a session.
    ///
    /// The window name is generated from the session prompt or directory name.
    /// The session ID is stored in a window option for later lookup.
    pub fn create_for_session(&self, session: &Session) -> Result<TmuxWindow, TmuxError> {
        let name_source = self.get_name_source(session);
        let window_name = self.generate_name(&name_source)?;

        // Check if a layout is configured
        let layout = load_layout(&self.config, self.config_dir.as_deref())?;

        let window_id = if let Some(layout) = layout {
            create_window_with_layout(&*self.backend, &window_name, &session.path, &layout)?
        } else {
            create_window(&*self.backend, &window_name, &session.path)?
        };

        let window = TmuxWindow::new(window_id, Arc::clone(&self.backend));

        // Execute configured on_create commands
        for cmd in &self.config.on_create {
            let expanded = cmd.replace("{worktree_path}", &session.path.display().to_string());
            if let Err(e) = window.send_keys(&expanded) {
                tracing::debug!(
                    session_id = %session.id,
                    window_id = %window.id(),
                    command = %cmd,
                    error = %e,
                    "Failed to execute on_create command"
                );
            }
        }

        // Store session ID in window option for later lookup
        if let Err(e) = window.set_option(TMUX_SESSION_ID_KEY, session.id.as_str()) {
            tracing::debug!(
                session_id = %session.id,
                window_id = %window.id(),
                error = %e,
                "Failed to set tmux window option"
            );
        }

        Ok(window)
    }

    /// Find or create a tmux window for a session.
    ///
    /// Returns the existing window if found, otherwise creates a new one.
    /// The second element of the tuple indicates whether the window was newly created.
    pub fn find_or_create_for_session(
        &self,
        session: &Session,
    ) -> Result<(TmuxWindow, bool), TmuxError> {
        if let Some(window) = self.find_by_session(session.id.as_str())? {
            Ok((window, false))
        } else {
            let window = self.create_for_session(session)?;
            Ok((window, true))
        }
    }

    /// Get the name source for a session (prompt or directory name).
    fn get_name_source(&self, session: &Session) -> String {
        if session.prompt.is_empty() {
            session
                .dir_name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| session.short_id().to_string())
        } else {
            session.prompt.clone()
        }
    }

    /// Generate a unique window name from a source string.
    fn generate_name(&self, source: &str) -> Result<String, TmuxError> {
        generate_window_name(source, &*self.backend)
    }
}

/// Builder helper for creating TmuxManager from Config.
impl SessionWindows {
    /// Create a TmuxManager from a full Config.
    ///
    /// This is a convenience method that extracts the tmux config and config_dir.
    pub fn from_config(backend: Arc<dyn TmuxBackend>, config: &Config) -> Result<Self, TmuxError> {
        Self::open(backend, config.tmux.clone(), config.config_dir.clone())
    }

    /// Try to create a TmuxManager from a full Config.
    ///
    /// Returns `None` if not inside tmux or tmux is not available.
    pub fn try_from_config(backend: Arc<dyn TmuxBackend>, config: &Config) -> Option<Self> {
        Self::from_config(backend, config).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Session, SessionId};
    use komrade_tmux::MockTmuxBackend;
    use std::path::Path;

    fn mock_backend() -> Arc<dyn TmuxBackend> {
        Arc::new(MockTmuxBackend::new())
    }

    fn test_session() -> Session {
        Session {
            id: SessionId::from("test-session-id"),
            path: PathBuf::from("/tmp/worktree"),
            branch: "feature/test".to_string(),
            prompt: "test prompt".to_string(),
            created_at: chrono::Utc::now(),
            source_path: None,
            parent: None,
        }
    }

    /// Helper to run tests that require TMUX env var to be set
    fn with_tmux_env<F, R>(f: F) -> R
    where
        F: FnOnce() -> R,
    {
        // Save original value
        let original = std::env::var("TMUX").ok();
        // Set TMUX env var
        // SAFETY: Tests run single-threaded via cargo test
        unsafe {
            std::env::set_var("TMUX", "/tmp/tmux-1000/default,12345,0");
        }
        let result = f();
        // Restore original value
        // SAFETY: Tests run single-threaded via cargo test
        unsafe {
            match original {
                Some(val) => std::env::set_var("TMUX", val),
                None => std::env::remove_var("TMUX"),
            }
        }
        result
    }

    /// Helper to run tests that require TMUX env var to be unset
    fn without_tmux_env<F, R>(f: F) -> R
    where
        F: FnOnce() -> R,
    {
        // Save original value
        let original = std::env::var("TMUX").ok();
        // Remove TMUX env var
        // SAFETY: Tests run single-threaded via cargo test
        unsafe {
            std::env::remove_var("TMUX");
        }
        let result = f();
        // Restore original value
        // SAFETY: Tests run single-threaded via cargo test
        if let Some(val) = original {
            unsafe {
                std::env::set_var("TMUX", val);
            }
        }
        result
    }

    #[test]
    fn test_open_inside_tmux() {
        with_tmux_env(|| {
            let backend = mock_backend();
            let result = SessionWindows::open(backend, TmuxConfig::default(), None);
            assert!(result.is_ok());
        });
    }

    #[test]
    fn test_open_outside_tmux_fails() {
        without_tmux_env(|| {
            let backend = mock_backend();
            let result = SessionWindows::open(backend, TmuxConfig::default(), None);
            assert!(result.is_err());
            assert!(matches!(result.unwrap_err(), TmuxError::NotInsideTmux));
        });
    }

    #[test]
    fn test_try_open_outside_tmux_returns_none() {
        without_tmux_env(|| {
            let backend = mock_backend();
            let result = SessionWindows::try_open(backend, TmuxConfig::default(), None);
            assert!(result.is_none());
        });
    }

    #[test]
    fn test_find_by_session_not_found() {
        with_tmux_env(|| {
            let backend = mock_backend();
            let manager = SessionWindows::open(backend, TmuxConfig::default(), None).unwrap();

            let result = manager.find_by_session("nonexistent");
            assert!(result.is_ok());
            assert!(result.unwrap().is_none());
        });
    }

    #[test]
    fn test_find_by_session_found() {
        with_tmux_env(|| {
            let backend = Arc::new(
                MockTmuxBackend::new()
                    .with_window("test-window", Path::new("/tmp"))
                    .with_window_option("@1", TMUX_SESSION_ID_KEY, "session-123"),
            );

            let manager = SessionWindows::open(backend, TmuxConfig::default(), None).unwrap();

            let result = manager.find_by_session("session-123");
            assert!(result.is_ok());
            let window = result.unwrap();
            assert!(window.is_some());
            assert_eq!(window.unwrap().id(), "@1");
        });
    }

    #[test]
    fn test_create_for_session() {
        with_tmux_env(|| {
            let backend = mock_backend();
            let manager =
                SessionWindows::open(backend.clone(), TmuxConfig::default(), None).unwrap();

            let session = test_session();
            let result = manager.create_for_session(&session);
            assert!(result.is_ok());

            let window = result.unwrap();
            // Window should have the session ID option set
            let stored_id = window.get_option(TMUX_SESSION_ID_KEY).unwrap();
            assert_eq!(stored_id, Some(session.id.as_str().to_string()));
        });
    }

    #[test]
    fn test_find_or_create_creates_new() {
        with_tmux_env(|| {
            let backend = mock_backend();
            let manager = SessionWindows::open(backend, TmuxConfig::default(), None).unwrap();

            let session = test_session();
            let (window, created) = manager.find_or_create_for_session(&session).unwrap();

            assert!(created);
            assert!(!window.id().is_empty());
        });
    }

    #[test]
    fn test_find_or_create_finds_existing() {
        with_tmux_env(|| {
            let session = test_session();
            let backend = Arc::new(
                MockTmuxBackend::new()
                    .with_window("test-window", Path::new("/tmp"))
                    .with_window_option("@1", TMUX_SESSION_ID_KEY, session.id.as_str()),
            );

            let manager = SessionWindows::open(backend, TmuxConfig::default(), None).unwrap();
            let (window, created) = manager.find_or_create_for_session(&session).unwrap();

            assert!(!created);
            assert_eq!(window.id(), "@1");
        });
    }

    #[test]
    fn test_create_for_session_with_on_create() {
        with_tmux_env(|| {
            let mock = Arc::new(MockTmuxBackend::new());
            let backend: Arc<dyn TmuxBackend> = Arc::clone(&mock) as Arc<dyn TmuxBackend>;
            let config = TmuxConfig {
                on_create: vec!["cd {worktree_path}".to_string(), "git status".to_string()],
                ..Default::default()
            };
            let manager = SessionWindows::open(backend, config, None).unwrap();

            let session = test_session();
            let window = manager.create_for_session(&session).unwrap();

            // Check that on_create commands were sent
            let sent = mock.sent_keys(window.id());
            assert_eq!(sent.len(), 2);
            assert!(sent[0].contains("/tmp/worktree"));
            assert_eq!(sent[1], "git status");
        });
    }
}
