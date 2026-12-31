use super::*;

/// display-popup -E [-c target-client] [-T title] [-w width] [-h height] shell-command
/// (alias: popup)
/// Run `shell-command` in a popup over the target client, closing it when
/// the command exits. From the command line, tmux waits for the popup and
/// exits with the command's status. While the client shows another popup,
/// it exits with 0 at once, and never runs the command.
pub struct DisplayPopup<'b, B: Backend> {
    backend: &'b B,
    client: Option<String>,
    title: Option<String>,
    size: Option<(u16, u16)>,
    command: String,
}

impl<'b, B: Backend> DisplayPopup<'b, B> {
    pub fn new(backend: &'b B, command: &str) -> Self {
        Self {
            backend,
            client: None,
            title: None,
            size: None,
            command: command.to_string(),
        }
    }

    pub fn client(mut self, client: &str) -> Self {
        self.client = Some(client.to_string());
        self
    }

    pub fn title(mut self, title: &str) -> Self {
        self.title = Some(title.to_string());
        self
    }

    pub fn size(mut self, width: u16, height: u16) -> Self {
        self.size = Some((width, height));
        self
    }
}

impl<B: Backend> HasBackend for DisplayPopup<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for DisplayPopup<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("display-popup").arg("-E");
        if let Some(client) = &self.client {
            builder.arg("-c").arg(client);
        }
        if let Some(title) = &self.title {
            builder.arg("-T").arg(title);
        }
        if let Some((width, height)) = self.size {
            builder.arg("-w").arg(&width.to_string());
            builder.arg("-h").arg(&height.to_string());
        }
        builder.arg(&self.command);
    }
}

impl<B: Backend> Cmd for DisplayPopup<'_, B> {
    /// What tmux exited with, or none when a signal ended it. It says of the command in the popup only what tmux does
    /// not say by itself.
    type Output = Option<i32>;
    const WAITS_FOR: WaitsFor = WaitsFor::Me;

    fn handle(process: CmdProcess) -> Result<Option<i32>, TmuxError> {
        match process.child {
            Some(mut child) => Ok(child.wait()?.code()),
            None => Ok(Some(0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn display_popup_runs_a_command_over_a_client_and_closes_with_it() {
        let backend = MockBackend::new();
        DisplayPopup::new(&backend, "'/bin/komrade' stop-ask x")
            .client("/dev/ttys004")
            .title(" KOMRADE ")
            .size(72, 12)
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec![
                "display-popup",
                "-E",
                "-c",
                "/dev/ttys004",
                "-T",
                " KOMRADE ",
                "-w",
                "72",
                "-h",
                "12",
                "'/bin/komrade' stop-ask x"
            ]
        );
    }
}
