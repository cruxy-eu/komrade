use std::sync::Arc;

use crate::client::{Client, Execute, Operations};
use crate::prelude::*;

use super::context::Context;

pub struct TmuxWindow<C: Context> {
    id: WindowId,
    name: String,
    index: usize,
    ctx: Arc<C>,
}

impl<C: Context> TmuxWindow<C> {
    pub fn new(id: WindowId, name: String, index: usize, ctx: Arc<C>) -> Self {
        Self {
            id,
            name,
            index,
            ctx,
        }
    }

    fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }
}

impl<C: Context> Window for TmuxWindow<C> {
    fn id(&self) -> &WindowId {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn index(&self) -> usize {
        self.index
    }

    fn select(&self) -> Result<(), TmuxError> {
        self.client()
            .select_window()
            .target(self.id.clone())
            .execute()
    }

    fn rename(&self, new_name: &str) -> Result<(), TmuxError> {
        self.client()
            .rename_window(new_name)
            .target(self.id.clone())
            .execute()
    }

    fn kill(&self) -> Result<(), TmuxError> {
        self.client()
            .kill_window()
            .target(self.id.clone())
            .execute()
    }

    fn send_keys(&self, keys: &str) -> Result<(), TmuxError> {
        self.client()
            .send_keys()
            .target(&self.id.to_string())
            .keys(&[keys, "Enter"])
            .execute()
    }

    fn get_option(&self, option: &str) -> Result<Option<String>, TmuxError> {
        let result = self
            .client()
            .show_options()
            .window()
            .target(&self.id.to_string())
            .option(option)
            .value_only()
            .execute();

        match result {
            Ok(output) => Ok(output.lines.into_iter().next()),
            Err(TmuxError::CommandError(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn set_option(&self, option: &str, value: &str) -> Result<(), TmuxError> {
        self.client()
            .set_option(option)
            .window()
            .target(&self.id.to_string())
            .value(value)
            .execute()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::test_helpers::MockBackend;
    use crate::window::context::MockContext;

    fn mock_window(backend: MockBackend) -> TmuxWindow<MockContext> {
        let ctx = Arc::new(MockContext::new(backend));
        let id = WindowId::new("@1").unwrap();
        TmuxWindow::new(id, "test".to_string(), 0, ctx)
    }

    #[test]
    fn test_select() {
        let backend = MockBackend::new().with_stdout("");
        let window = mock_window(backend);
        window.select().unwrap();
        let args = window.ctx.backend().last_args();
        assert_eq!(args, vec!["select-window", "-t", "@1"]);
    }

    #[test]
    fn test_kill() {
        let backend = MockBackend::new().with_stdout("");
        let window = mock_window(backend);
        window.kill().unwrap();
        let args = window.ctx.backend().last_args();
        assert_eq!(args, vec!["kill-window", "-t", "@1"]);
    }

    #[test]
    fn test_rename() {
        let backend = MockBackend::new().with_stdout("");
        let window = mock_window(backend);
        window.rename("new-name").unwrap();
        let args = window.ctx.backend().last_args();
        assert_eq!(args, vec!["rename-window", "-t", "@1", "new-name"]);
    }

    #[test]
    fn test_send_keys_appends_enter() {
        let backend = MockBackend::new().with_stdout("");
        let window = mock_window(backend);
        window.send_keys("ls -la").unwrap();
        let args = window.ctx.backend().last_args();
        assert_eq!(args, vec!["send-keys", "-t", "@1", "ls -la", "Enter"]);
    }

    #[test]
    fn test_set_option() {
        let backend = MockBackend::new().with_stdout("");
        let window = mock_window(backend);
        window.set_option("@my-option", "my-value").unwrap();
        let args = window.ctx.backend().last_args();
        assert_eq!(
            args,
            vec!["set-option", "-w", "-t", "@1", "@my-option", "my-value"]
        );
    }

    #[test]
    fn test_get_option() {
        let backend = MockBackend::new().with_stdout("my-value\n");
        let window = mock_window(backend);
        let value = window.get_option("@my-option").unwrap();
        assert_eq!(value, Some("my-value".to_string()));
        let args = window.ctx.backend().last_args();
        assert_eq!(
            args,
            vec!["show-options", "-w", "-v", "-t", "@1", "@my-option"]
        );
    }

    #[test]
    fn test_get_option_unset_returns_none() {
        let backend = MockBackend::new().with_stdout("");
        let window = mock_window(backend);
        let value = window.get_option("@unset-option").unwrap();
        assert_eq!(value, None);
    }
}
