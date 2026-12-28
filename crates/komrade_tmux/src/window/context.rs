use crate::TmuxConfig;
use crate::client::test_helpers::MockBackend;
use crate::client::{Backend, RawBackend};

pub trait Context: Send + Sync {
    type Backend: Backend;
    fn backend(&self) -> &Self::Backend;
    fn config(&self) -> &TmuxConfig;
}

pub struct TmuxContext {
    backend: RawBackend,
    config: TmuxConfig,
}

impl TmuxContext {
    /// The default tmux server. Its commands drop the variables `dropped` from their environment.
    pub fn new(config: TmuxConfig, dropped: &'static [&'static str]) -> Self {
        Self {
            backend: RawBackend::new(dropped),
            config,
        }
    }
}

impl Context for TmuxContext {
    type Backend = RawBackend;
    fn backend(&self) -> &RawBackend {
        &self.backend
    }
    fn config(&self) -> &TmuxConfig {
        &self.config
    }
}

pub struct MockContext {
    backend: MockBackend,
    config: TmuxConfig,
}

impl MockContext {
    pub fn new(backend: MockBackend) -> Self {
        Self {
            backend,
            config: TmuxConfig::default(),
        }
    }
}

impl Context for MockContext {
    type Backend = MockBackend;
    fn backend(&self) -> &MockBackend {
        &self.backend
    }
    fn config(&self) -> &TmuxConfig {
        &self.config
    }
}
