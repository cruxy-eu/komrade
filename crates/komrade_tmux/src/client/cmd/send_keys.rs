use super::*;

/// send-keys [-FHlMRX] [-c target-client] [-N repeat-count] [-t target-pane] key ...
/// (alias: send)
/// Send keys to a window or pane.
pub struct SendKeys<'b, B: Backend> {
    backend: &'b B,
    target: Option<String>,
    keys: Vec<String>,
    literal: bool,
    hex: bool,
    repeat_count: Option<u32>,
}

impl<'b, B: Backend> SendKeys<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            target: None,
            keys: Vec::new(),
            literal: false,
            hex: false,
            repeat_count: None,
        }
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }

    pub fn key(mut self, key: &str) -> Self {
        self.keys.push(key.to_string());
        self
    }

    pub fn keys(mut self, keys: &[&str]) -> Self {
        self.keys.extend(keys.iter().map(|k| k.to_string()));
        self
    }

    pub fn literal(mut self) -> Self {
        self.literal = true;
        self
    }

    pub fn hex(mut self) -> Self {
        self.hex = true;
        self
    }

    pub fn repeat_count(mut self, count: u32) -> Self {
        self.repeat_count = Some(count);
        self
    }
}

impl<B: Backend> HasBackend for SendKeys<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for SendKeys<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("send-keys");
        if self.literal {
            builder.arg("-l");
        }
        if self.hex {
            builder.arg("-H");
        }
        if let Some(count) = self.repeat_count {
            builder.arg("-N").arg(&count.to_string());
        }
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
        if self.literal {
            // A text may start as an option does.
            builder.arg("--");
        }
        for key in &self.keys {
            builder.arg(key);
        }
    }
}

impl<B: Backend> Cmd for SendKeys<'_, B> {
    type Output = ();

    fn handle(mut process: CmdProcess) -> Result<(), TmuxError> {
        if let Some(mut child) = process.child {
            let status = child.wait()?;
            if !status.success() {
                let mut err = String::new();
                process.stderr.read_to_string(&mut err)?;
                return Err(TmuxError::CommandError(err));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_send_keys_basic() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = SendKeys::new(&backend)
            .keys(&["ls", "Enter"])
            .execute()
            .unwrap();
        assert_eq!(backend.last_args(), vec!["send-keys", "ls", "Enter"]);
    }

    #[test]
    fn test_send_keys_with_target() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = SendKeys::new(&backend)
            .target("%1")
            .key("Enter")
            .execute()
            .unwrap();
        assert_eq!(backend.last_args(), vec!["send-keys", "-t", "%1", "Enter"]);
    }

    #[test]
    fn test_send_keys_with_literal() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = SendKeys::new(&backend)
            .literal()
            .key("hello world")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["send-keys", "-l", "--", "hello world"]
        );
    }
}
