use std::sync::Mutex;

use crate::prelude::*;

use super::{Window, Windows};

#[derive(Debug, Clone, PartialEq)]
pub enum MockCall {
    Select,
    Kill,
    Rename(String),
    SendKeys(String),
    GetOption(String),
    SetOption(String, String),
}

pub struct MockWindow {
    id: WindowId,
    name: String,
    index: usize,
    calls: Mutex<Vec<MockCall>>,
    option_values: Mutex<Vec<(String, String)>>,
    send_keys_error: Mutex<Option<TmuxError>>,
}

impl MockWindow {
    pub fn new(id: impl Into<WindowId>, name: &str) -> Self {
        Self {
            id: id.into(),
            name: name.to_string(),
            index: 0,
            calls: Mutex::new(Vec::new()),
            option_values: Mutex::new(Vec::new()),
            send_keys_error: Mutex::new(None),
        }
    }

    /// Configure send_keys to return an error.
    pub fn with_send_keys_error(self, error: TmuxError) -> Self {
        *self.send_keys_error.lock().unwrap() = Some(error);
        self
    }

    pub fn with_option(self, key: &str, value: &str) -> Self {
        self.option_values
            .lock()
            .unwrap()
            .push((key.to_string(), value.to_string()));
        self
    }

    pub fn calls(&self) -> Vec<MockCall> {
        self.calls.lock().unwrap().clone()
    }

    /// Assert that the recorded calls match the expected calls exactly.
    #[track_caller]
    pub fn assert_calls(&self, expected: &[MockCall]) {
        assert_eq!(self.calls(), expected);
    }
}

impl Window for MockWindow {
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
        self.calls.lock().unwrap().push(MockCall::Select);
        Ok(())
    }

    fn rename(&self, new_name: &str) -> Result<(), TmuxError> {
        self.calls
            .lock()
            .unwrap()
            .push(MockCall::Rename(new_name.to_string()));
        Ok(())
    }

    fn kill(&self) -> Result<(), TmuxError> {
        self.calls.lock().unwrap().push(MockCall::Kill);
        Ok(())
    }

    fn send_keys(&self, keys: &str) -> Result<(), TmuxError> {
        self.calls
            .lock()
            .unwrap()
            .push(MockCall::SendKeys(keys.to_string()));
        if let Some(err) = self.send_keys_error.lock().unwrap().take() {
            return Err(err);
        }
        Ok(())
    }

    fn get_option(&self, option: &str) -> Result<Option<String>, TmuxError> {
        self.calls
            .lock()
            .unwrap()
            .push(MockCall::GetOption(option.to_string()));
        let opts = self.option_values.lock().unwrap();
        Ok(opts
            .iter()
            .find(|(k, _)| k == option)
            .map(|(_, v)| v.clone()))
    }

    fn set_option(&self, option: &str, value: &str) -> Result<(), TmuxError> {
        self.calls
            .lock()
            .unwrap()
            .push(MockCall::SetOption(option.to_string(), value.to_string()));
        self.option_values
            .lock()
            .unwrap()
            .push((option.to_string(), value.to_string()));
        Ok(())
    }
}

pub struct MockWindows {
    windows: Mutex<Vec<MockWindow>>,
}

impl Default for MockWindows {
    fn default() -> Self {
        Self::new()
    }
}

impl MockWindows {
    pub fn new() -> Self {
        Self {
            windows: Mutex::new(Vec::new()),
        }
    }

    pub fn with_window(self, window: MockWindow) -> Self {
        self.windows.lock().unwrap().push(window);
        self
    }
}

impl Windows for MockWindows {
    type Window = MockWindow;

    fn list_windows(&self) -> Result<Vec<MockWindow>, TmuxError> {
        let windows = self.windows.lock().unwrap();
        Ok(windows
            .iter()
            .map(|w| {
                let mut mock = MockWindow::new(w.id.clone(), &w.name);
                mock.index = w.index;
                let opts = w.option_values.lock().unwrap();
                for (k, v) in opts.iter() {
                    mock.option_values
                        .lock()
                        .unwrap()
                        .push((k.clone(), v.clone()));
                }
                mock
            })
            .collect())
    }

    fn create_new<P: AsRef<std::path::Path>>(
        &self,
        name: &str,
        _path: P,
    ) -> Result<MockWindow, TmuxError> {
        let count = self.windows.lock().unwrap().len();
        let id = WindowId::new(&format!("@{}", count + 100)).unwrap();
        let window = MockWindow::new(id, name);
        Ok(window)
    }

    fn find_by_id(&self, id: WindowId) -> Result<Option<MockWindow>, TmuxError> {
        let windows = self.list_windows()?;
        Ok(windows.into_iter().find(|w| *w.id() == id))
    }

    fn find_by_option(&self, key: &str, value: &str) -> Result<Option<MockWindow>, TmuxError> {
        let windows = self.list_windows()?;
        for w in windows {
            if let Ok(Some(v)) = w.get_option(key)
                && v == value {
                    return Ok(Some(w));
                }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mock_window_records_calls() {
        let id = WindowId::new("@1").unwrap();
        let window = MockWindow::new(id, "test");
        window.select().unwrap();
        window.send_keys("ls").unwrap();
        window.rename("new").unwrap();
        window.kill().unwrap();
        assert_eq!(
            window.calls(),
            vec![
                MockCall::Select,
                MockCall::SendKeys("ls".to_string()),
                MockCall::Rename("new".to_string()),
                MockCall::Kill,
            ]
        );
    }

    #[test]
    fn test_mock_window_options() {
        let id = WindowId::new("@1").unwrap();
        let window = MockWindow::new(id, "test").with_option("@key", "val");
        assert_eq!(window.get_option("@key").unwrap(), Some("val".to_string()));
        assert_eq!(window.get_option("@other").unwrap(), None);
    }

    #[test]
    fn test_mock_window_set_option() {
        let id = WindowId::new("@1").unwrap();
        let window = MockWindow::new(id, "test");
        window.set_option("@key", "val").unwrap();
        assert_eq!(window.get_option("@key").unwrap(), Some("val".to_string()));
        assert_eq!(
            window.calls(),
            vec![
                MockCall::SetOption("@key".to_string(), "val".to_string()),
                MockCall::GetOption("@key".to_string()),
            ]
        );
    }

    #[test]
    fn test_mock_windows_list() {
        let w1 = MockWindow::new("@1","dev");
        let w2 = MockWindow::new("@2","build");
        let ws = MockWindows::new().with_window(w1).with_window(w2);
        let windows = ws.list_windows().unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].name(), "dev");
        assert_eq!(windows[1].name(), "build");
    }

    #[test]
    fn test_mock_windows_create() {
        let ws = MockWindows::new();
        let window = ws.create_new("editor", "/tmp").unwrap();
        assert_eq!(window.name(), "editor");
    }

    #[test]
    fn test_mock_windows_find_by_id() {
        let w1 = MockWindow::new("@1","dev");
        let ws = MockWindows::new().with_window(w1);
        let found = ws
            .find_by_id(WindowId::new("@1").unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(found.name(), "dev");
        assert!(
            ws.find_by_id(WindowId::new("@99").unwrap())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn test_mock_windows_find_by_option() {
        let w1 =
            MockWindow::new("@1","dev").with_option("@role", "editor");
        let w2 =
            MockWindow::new("@2","build").with_option("@role", "runner");
        let ws = MockWindows::new().with_window(w1).with_window(w2);
        let found = ws.find_by_option("@role", "runner").unwrap().unwrap();
        assert_eq!(found.name(), "build");
        assert!(ws.find_by_option("@role", "missing").unwrap().is_none());
    }
}
