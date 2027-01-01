use komrade_kernel::{DispatchId, SessionId, WorkspaceAddress};

/// One attempt at a task, by one worker. It is a part of its [`Mission`](crate::Mission), which alone changes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispatch {
    pub id: DispatchId,
    pub place: Place,
    pub state: DispatchState,
}

/// Where the worker of a dispatch is to work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A workspace of its own, which is made for it.
    New,
    In {
        workspace: WorkspaceAddress,
    },
}

/// The session that works on a dispatch, and where it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    pub session: SessionId,
    pub workspace: WorkspaceAddress,
}

/// How far a dispatch is. One that ended never opens again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchState {
    /// Its workspace is made, and its agent started.
    Starting,
    Working {
        worker: Worker,
    },
    /// Its coordinator or I ended it before it was reported.
    Stopped {
        worker: Option<Worker>,
    },
}

impl Dispatch {
    /// Whether it still goes on.
    pub fn is_open(&self) -> bool {
        match self.state {
            DispatchState::Starting | DispatchState::Working { .. } => true,
            DispatchState::Stopped { .. } => false,
        }
    }

    /// Who works on it, or did.
    pub fn worker(&self) -> Option<&Worker> {
        match &self.state {
            DispatchState::Working { worker } => Some(worker),
            DispatchState::Stopped { worker } => worker.as_ref(),
            DispatchState::Starting => None,
        }
    }
}
