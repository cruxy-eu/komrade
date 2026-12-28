use std::sync::Arc;

use crate::client::{Client, Execute, Operations};
use crate::prelude::*;

use super::context::{Context, TmuxContext};
use super::tmux_window::TmuxWindow;

pub struct TmuxWindows<C: Context> {
    ctx: Arc<C>,
}

impl<C: Context> TmuxWindows<C> {
    pub fn new(ctx: Arc<C>) -> Self {
        Self { ctx }
    }

    fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }
}

impl TmuxWindows<TmuxContext> {
    pub fn open(config: TmuxConfig, dropped: &'static [&'static str]) -> Result<Self, TmuxError> {
        if std::env::var("TMUX").is_err() {
            return Err(TmuxError::NotInsideTmux);
        }
        let ctx = Arc::new(TmuxContext::new(config, dropped));
        Ok(Self { ctx })
    }
}

impl<C: Context> Windows for TmuxWindows<C> {
    type Window = TmuxWindow<C>;

    fn list_windows(&self) -> Result<Vec<TmuxWindow<C>>, TmuxError> {
        let output = self
            .client()
            .list_windows()
            .format("#{window_id}\t#{window_name}\t#{window_index}")
            .execute()?;

        let mut windows = Vec::new();
        for line in output.lines {
            match line.splitn(3, '\t').collect::<Vec<_>>()[..] {
                [id, name, index] => {
                    let id = WindowId::new(id)?;
                    let index = index.parse().unwrap_or(0);
                    windows.push(TmuxWindow::new(
                        id,
                        name.to_string(),
                        index,
                        Arc::clone(&self.ctx),
                    ));
                }
                _ => continue,
            }
        }
        Ok(windows)
    }

    fn create_new<P: AsRef<std::path::Path>>(
        &self,
        name: &str,
        path: P,
    ) -> Result<TmuxWindow<C>, TmuxError> {
        let output = self
            .client()
            .new_window()
            .detached()
            .print()
            .format("#{window_id}\t#{window_index}")
            .name(name)
            .start_directory(path.as_ref().to_str().unwrap_or("."))
            .execute()?;

        let line = output
            .line
            .ok_or_else(|| TmuxError::CommandError("new-window returned no output".to_string()))?;
        let (id_str, index_str) = line.split_once('\t').unwrap_or((&line, "0"));
        let id = WindowId::new(id_str)?;
        let index = index_str.parse().unwrap_or(0);

        Ok(TmuxWindow::new(
            id,
            name.to_string(),
            index,
            Arc::clone(&self.ctx),
        ))
    }

    fn find_by_id(&self, id: WindowId) -> Result<Option<TmuxWindow<C>>, TmuxError> {
        let windows = self.list_windows()?;
        Ok(windows.into_iter().find(|w| *w.id() == id))
    }

    fn find_by_option(&self, key: &str, value: &str) -> Result<Option<TmuxWindow<C>>, TmuxError> {
        let format = format!("#{{window_id}}\t#{{window_name}}\t#{{window_index}}\t#{{{key}}}");
        let output = self.client().list_windows().format(&format).execute()?;

        for line in output.lines {
            match line.splitn(4, '\t').collect::<Vec<_>>()[..] {
                [id, name, index, opt] if opt == value => {
                    let id = WindowId::new(id)?;
                    let index = index.parse().unwrap_or(0);
                    return Ok(Some(TmuxWindow::new(
                        id,
                        name.to_string(),
                        index,
                        Arc::clone(&self.ctx),
                    )));
                }
                _ => continue,
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::test_helpers::MockBackend;
    use crate::window::context::MockContext;

    fn mock_windows(backend: MockBackend) -> TmuxWindows<MockContext> {
        let ctx = Arc::new(MockContext::new(backend));
        TmuxWindows::new(ctx)
    }

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn tmux_windows_is_send_and_sync() {
        assert_send::<TmuxWindows<TmuxContext>>();
        assert_sync::<TmuxWindows<TmuxContext>>();
    }

    #[test]
    fn test_list_windows() {
        let backend = MockBackend::new().with_stdout("@1\tdev\t0\n@2\tbuild\t1\n");
        let ws = mock_windows(backend);
        let windows = ws.list_windows().unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].id().to_string(), "@1");
        assert_eq!(windows[0].name(), "dev");
        assert_eq!(windows[0].index(), 0);
        assert_eq!(windows[1].id().to_string(), "@2");
        assert_eq!(windows[1].name(), "build");
        assert_eq!(windows[1].index(), 1);
    }

    #[test]
    fn test_list_windows_empty() {
        let backend = MockBackend::new().with_stdout("");
        let ws = mock_windows(backend);
        let windows = ws.list_windows().unwrap();
        assert!(windows.is_empty());
    }

    #[test]
    fn test_create_new() {
        let backend = MockBackend::new().with_stdout("@3\t2\n");
        let ws = mock_windows(backend);
        let window = ws.create_new("editor", "/home/user").unwrap();
        assert_eq!(window.id().to_string(), "@3");
        assert_eq!(window.name(), "editor");
        assert_eq!(window.index(), 2);
        let args = ws.ctx.backend().last_args();
        assert_eq!(
            args,
            vec![
                "new-window",
                "-d",
                "-P",
                "-n",
                "editor",
                "-c",
                "/home/user",
                "-F",
                "#{window_id}\t#{window_index}"
            ]
        );
    }

    #[test]
    fn test_find_by_id_found() {
        let backend = MockBackend::new().with_stdout("@1\tdev\t0\n@2\tbuild\t1\n");
        let ws = mock_windows(backend);
        let id = WindowId::new("@2").unwrap();
        let window = ws.find_by_id(id).unwrap().unwrap();
        assert_eq!(window.name(), "build");
    }

    #[test]
    fn test_find_by_id_not_found() {
        let backend = MockBackend::new().with_stdout("@1\tdev\t0\n");
        let ws = mock_windows(backend);
        let id = WindowId::new("@99").unwrap();
        let window = ws.find_by_id(id).unwrap();
        assert!(window.is_none());
    }

    #[test]
    fn test_find_by_option() {
        let backend = MockBackend::new().with_stdout("@1\tdev\t0\twrong\n@2\tbuild\t1\tmatch\n");
        let ws = mock_windows(backend);
        let window = ws.find_by_option("@my-key", "match").unwrap().unwrap();
        assert_eq!(window.id().to_string(), "@2");
        assert_eq!(window.name(), "build");
        assert_eq!(window.index(), 1);
    }

    #[test]
    fn test_find_by_option_not_found() {
        let backend = MockBackend::new().with_stdout("@1\tdev\t0\tother\n");
        let ws = mock_windows(backend);
        let result = ws.find_by_option("@my-key", "match").unwrap();
        assert!(result.is_none());
    }
}
