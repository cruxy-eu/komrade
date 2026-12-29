use crate::client::test_helpers::MockBackend;
use crate::client::{Backend, RawBackend};

pub trait Context: Send + Sync {
    type Backend: Backend;
    fn backend(&self) -> &Self::Backend;
}

pub struct TmuxContext {
    backend: RawBackend,
}

impl TmuxContext {
    /// The default tmux server. Its commands drop the variables `dropped` from their environment.
    pub fn new(dropped: &'static [&'static str]) -> Self {
        Self {
            backend: RawBackend::new(dropped),
        }
    }
}

impl Context for TmuxContext {
    type Backend = RawBackend;
    fn backend(&self) -> &RawBackend {
        &self.backend
    }
}

pub struct MockContext {
    backend: MockBackend,
}

impl MockContext {
    pub fn new(backend: MockBackend) -> Self {
        Self { backend }
    }
}

impl Context for MockContext {
    type Backend = MockBackend;
    fn backend(&self) -> &MockBackend {
        &self.backend
    }
}
