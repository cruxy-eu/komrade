use super::*;
use std::collections::VecDeque;
use std::process::Command;
use std::sync::Mutex;

pub struct MockBackend {
    pub captured_args: Mutex<Vec<Vec<String>>>,
    pub stdout_response: Mutex<String>,
    responses: Mutex<VecDeque<String>>,
    /// What runs in place of a tmux client, as a line for `sh`.
    client: Option<String>,
    /// What tmux exits with after a popup.
    popup_exit: Option<u8>,
    /// How many times more the clients cannot be listed.
    failed_lists: Mutex<usize>,
    /// The commands that tmux does not answer in time.
    hangs_at: &'static [&'static str],
    not_read_at: &'static [&'static str],
    hangs: Hangs,
    /// What tmux says to every command, which it refuses.
    refuses: Option<&'static str>,
}

impl Default for MockBackend {
    fn default() -> Self {
        Self {
            captured_args: Mutex::new(Vec::new()),
            stdout_response: Mutex::new(String::new()),
            responses: Mutex::new(VecDeque::new()),
            client: None,
            popup_exit: None,
            failed_lists: Mutex::new(0),
            hangs_at: &[],
            not_read_at: &[],
            hangs: Hangs::default(),
            refuses: None,
        }
    }
}
impl MockBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_stdout(self, response: &str) -> Self {
        *self.stdout_response.lock().unwrap() = response.to_string();
        self
    }

    pub fn with_responses(self, responses: Vec<&str>) -> Self {
        *self.responses.lock().unwrap() = responses.into_iter().map(|s| s.to_string()).collect();
        self
    }

    /// Have the shell line `client` run where a tmux client would. It is none, so the clients cannot be listed then.
    pub fn with_client(mut self, client: &str) -> Self {
        self.client = Some(client.to_string());
        self.with_failed_lists(usize::MAX)
    }

    /// Have tmux exit with `code` after a popup.
    pub fn with_popup_exit(mut self, code: u8) -> Self {
        self.popup_exit = Some(code);
        self
    }

    /// Have tmux not answer these `commands` in time.
    pub fn with_no_answer_to(mut self, commands: &'static [&'static str]) -> Self {
        self.hangs_at = commands;
        self
    }

    /// Have what tmux answers to these `commands` be lost.
    pub fn with_unread_answer_to(mut self, commands: &'static [&'static str]) -> Self {
        self.not_read_at = commands;
        self
    }

    /// Have tmux refuse every command, and say `why`.
    pub fn with_refusal(mut self, why: &'static str) -> Self {
        self.refuses = Some(why);
        self
    }

    /// Have the clients not be listed the first `times`.
    pub fn with_failed_lists(self, times: usize) -> Self {
        *self.failed_lists.lock().unwrap() = times;
        self
    }

    /// Writes the arguments down, and says which command of tmux they are.
    fn capture<A: Args>(&self, args: &A) -> String {
        let mut builder = ArgCapture::new();
        args.apply(&mut builder);
        let name = builder.args.first().cloned().unwrap_or_default();
        self.captured_args.lock().unwrap().push(builder.args);
        name
    }

    pub fn last_args(&self) -> Vec<String> {
        self.captured_args
            .lock()
            .unwrap()
            .last()
            .cloned()
            .unwrap_or_default()
    }

    pub fn all_args(&self) -> Vec<Vec<String>> {
        self.captured_args.lock().unwrap().clone()
    }
}

impl Backend for MockBackend {
    fn command<A: Args>(&self, args: &A) -> Command {
        self.capture(args);
        let mut command = Command::new("sh");
        command.arg("-c");
        command.arg(self.client.as_deref().unwrap_or("true"));
        command
    }

    fn hangs(&self) -> &Hangs {
        &self.hangs
    }

    fn call<A: Args>(&self, args: &A, _: WaitsFor) -> Result<CmdProcess, TmuxError> {
        let name = self.capture(args);
        if self.hangs_at.contains(&name.as_str()) {
            let within = std::time::Duration::from_secs(1);
            return Err(TmuxError::NoAnswer { within });
        }
        if self.not_read_at.contains(&name.as_str()) {
            let reason = "the pipe broke".to_owned();
            return Err(TmuxError::NotRead { reason });
        }
        if let Some(why) = self.refuses {
            return Err(TmuxError::CommandError(why.to_owned()));
        }
        if name == "list-clients" {
            let mut failed_lists = self.failed_lists.lock().unwrap();
            if let Some(left) = failed_lists.checked_sub(1) {
                *failed_lists = left;
                return Err(TmuxError::CommandFailed);
            }
        }

        let response = {
            let mut queue = self.responses.lock().unwrap();
            if let Some(next) = queue.pop_front() {
                next
            } else {
                self.stdout_response.lock().unwrap().clone()
            }
        };

        let popup_exit = self.popup_exit.filter(|_| name == "display-popup");
        let child = popup_exit.map(|code| {
            Command::new("sh")
                .args(["-c", &format!("exit {code}")])
                .spawn()
        });

        Ok(CmdProcess {
            stdout: Box::new(std::io::Cursor::new(
                told(&response, &self.last_args()).into_bytes(),
            )),
            stderr: Box::new(std::io::Cursor::new(Vec::new())),
            child: child.transpose()?,
        })
    }
}

/// Ends a line of a response where tmux had no time for the rest of it.
pub const CUT: char = '✂';

/// `response` as tmux says it for a format that asks for its process on both sides: in front of each line, and behind each
/// that it did not cut.
fn told(response: &str, asked: &[String]) -> String {
    let ends = asked.iter().any(|arg| arg.starts_with("#{pid}\t"));
    let is_one = asked.first().is_some_and(|name| name == "display-message");
    let response = match response {
        "" if ends && is_one => "\n",
        other => other,
    };
    response
        .split_inclusive('\n')
        .map(|line| match line.trim_end_matches('\n') {
            cut if cut.ends_with(CUT) => format!("4242\t{}\n", cut.trim_end_matches(CUT)),
            whole if ends => format!("4242\t{whole}\t4242\n"),
            _ => line.to_owned(),
        })
        .collect()
}

#[derive(Default)]
pub struct ArgCapture {
    pub args: Vec<String>,
}

impl ArgCapture {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CmdBuilder for ArgCapture {
    fn arg(&mut self, value: &str) -> &mut Self {
        self.args.push(value.to_string());
        self
    }
}
