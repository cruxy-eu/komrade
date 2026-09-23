use super::*;
use std::collections::VecDeque;
use std::sync::Mutex;

pub struct MockBackend {
    pub captured_args: Mutex<Vec<Vec<String>>>,
    pub stdout_response: Mutex<String>,
    responses: Mutex<VecDeque<String>>,
}

impl Default for MockBackend {
    fn default() -> Self {
        Self {
            captured_args: Mutex::new(Vec::new()),
            stdout_response: Mutex::new(String::new()),
            responses: Mutex::new(VecDeque::new()),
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
    fn call<A: Args>(&self, args: &A) -> Result<CmdProcess, TmuxError> {
        let mut builder = ArgCapture::new();
        args.apply(&mut builder);
        self.captured_args.lock().unwrap().push(builder.args);

        let response = {
            let mut queue = self.responses.lock().unwrap();
            if let Some(next) = queue.pop_front() {
                next
            } else {
                self.stdout_response.lock().unwrap().clone()
            }
        };

        Ok(CmdProcess {
            stdout: Box::new(std::io::Cursor::new(response.into_bytes())),
            stderr: Box::new(std::io::Cursor::new(Vec::new())),
            child: None,
        })
    }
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
