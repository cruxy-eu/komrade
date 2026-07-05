//! Reactive store for the [`Workflow`].
//!
//! The workflow is small and mostly static (phases are hardcoded), so this
//! store keeps the whole [`Workflow`] in one reactive cell rather than scoping
//! per phase. Reads clone out plain values; the view never holds a lock.

use dioxus::prelude::*;

use crate::app::core::client::use_api_client;
use crate::app::features::workflow::{Phase, PhaseId, Workflow};

/// Shared, reactive access to the workflow's phases.
#[derive(Clone, Copy)]
pub struct WorkflowStore {
    workflow: Store<Workflow>,
}

impl WorkflowStore {
    /// The phases in display order.
    pub fn phases(&self) -> Vec<Phase> {
        self.workflow.read().phases.clone()
    }

    /// Look up a phase by id.
    pub fn phase(&self, id: &PhaseId) -> Option<Phase> {
        self.workflow
            .read()
            .phases
            .iter()
            .find(|p| &p.id == id)
            .cloned()
    }

    /// Toggle a phase's auto-play flag.
    pub fn toggle_auto_play(&self, id: &PhaseId) {
        let mut workflow = self.workflow;
        if let Some(phase) = workflow.write().phases.iter_mut().find(|p| &p.id == id) {
            phase.auto_play = !phase.auto_play;
        }
    }
}

/// Install the [`WorkflowStore`] into context and load the workflow from the API.
pub fn use_workflow_store_provider() {
    let workflow = use_store(|| Workflow { phases: Vec::new() });
    use_context_provider(|| WorkflowStore { workflow });

    let client = use_api_client();
    use_future(move || {
        let client = client.clone();
        let mut workflow = workflow;
        async move {
            if let Ok(view) = client.workflow().get().await {
                *workflow.write() = view;
            }
        }
    });
}

/// Access the shared [`WorkflowStore`].
pub fn use_workflow_store() -> WorkflowStore {
    use_context::<WorkflowStore>()
}
