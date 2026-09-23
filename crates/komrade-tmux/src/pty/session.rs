use std::fmt;
use std::sync::Arc;

use komrade_pty::{AliveError, AttachError, KillError, Pty, PtyName};

use crate::Context;
use crate::client::{Client, Execute, Operations};

use super::exact;

/// Handle to a komrade session running as a tmux session.
pub struct TmuxPty<C: Context> {
    name: PtyName,
    ctx: Arc<C>,
}

impl<C: Context> TmuxPty<C> {
    pub(crate) fn new(name: PtyName, ctx: Arc<C>) -> Self {
        Self { name, ctx }
    }

    fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }
}

impl<C: Context> fmt::Debug for TmuxPty<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TmuxPty").field("name", &self.name).finish()
    }
}

impl<C: Context + 'static> Pty for TmuxPty<C> {
    fn attach(&self) -> exn::Result<(), AttachError> {
        self.client()
            .attach_session(&exact(&self.name))
            .execute()
            .map_err(|_| AttachError::Failed)?;
        Ok(())
    }

    fn switch_to(&self) -> exn::Result<(), AttachError> {
        self.client()
            .switch_client(&exact(&self.name))
            .execute()
            .map_err(|_| AttachError::Failed)?;
        Ok(())
    }

    fn is_alive(&self) -> exn::Result<bool, AliveError> {
        let alive = self
            .client()
            .has_session(&exact(&self.name))
            .execute()
            .map_err(|_| AliveError::Failed)?;
        Ok(alive)
    }

    fn kill(&self) -> exn::Result<(), KillError> {
        self.client()
            .kill_session(&exact(&self.name))
            .execute()
            .map_err(|_| KillError::Failed)?;
        Ok(())
    }

    fn name(&self) -> &PtyName {
        &self.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MockContext;
    use crate::client::test_helpers::MockBackend;

    fn mock_pty() -> TmuxPty<MockContext> {
        let ctx = Arc::new(MockContext::new(MockBackend::new().with_stdout("")));
        TmuxPty::new(PtyName::new("fix-login"), ctx)
    }

    fn last_args(pty: &TmuxPty<MockContext>) -> Vec<String> {
        pty.ctx.backend().last_args()
    }

    #[test]
    fn switch_to_switches_the_client_to_the_exact_session() {
        let pty = mock_pty();
        pty.switch_to().unwrap();
        let args = last_args(&pty);
        assert!(args.contains(&"switch-client".to_string()));
        assert!(args.windows(2).any(|w| w == ["-t", "=fix-login"]));
    }

    #[test]
    fn attach_attaches_to_the_exact_session() {
        let pty = mock_pty();
        pty.attach().unwrap();
        let args = last_args(&pty);
        assert!(args.contains(&"attach-session".to_string()));
        assert!(args.windows(2).any(|w| w == ["-t", "=fix-login"]));
    }

    #[test]
    fn kill_kills_the_exact_session_on_the_default_server() {
        let pty = mock_pty();
        pty.kill().unwrap();
        let args = last_args(&pty);
        assert!(args.contains(&"kill-session".to_string()));
        assert!(!args.contains(&"-S".to_string()));
        assert!(args.windows(2).any(|w| w == ["-t", "=fix-login"]));
    }
}
