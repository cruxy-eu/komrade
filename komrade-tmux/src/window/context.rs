use crate::client::test_helpers::MockBackend;
use crate::client::{Backend, RawBackend};

pub trait Context: Send + Sync {
    type Backend: Backend;
    fn backend(&self) -> &Self::Backend;
}

pub struct TmuxContext {
    backend: RawBackend,
}

impl Default for TmuxContext {
    fn default() -> Self {
        Self {
            backend: RawBackend::new(),
        }
    }
}

impl TmuxContext {
    pub fn new() -> Self {
        Self::default()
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
