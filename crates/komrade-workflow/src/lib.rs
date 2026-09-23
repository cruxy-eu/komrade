//! The workflow domain: the ordered phases a ticket moves through.
//!
//! A [`Workflow`] owns its [`Phase`]s.
//! A phase carries the behavior of being in it — the [`PhaseAction`] that runs
//! when a ticket plays, and whether entering it auto-plays.

mod phase_id;

pub use phase_id::PhaseId;

use serde::{Deserialize, Serialize};

/// What playing a ticket in a phase does.
///
/// This is the extension seam: new phase behaviors are new variants.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PhaseAction {
    /// Playing does nothing but mark the ticket running.
    None,
    /// Start an agent session for the ticket, using the given agents.
    StartAgent { agent_ids: Vec<String> },
    /// Run a shell command (tests are just a command).
    RunCmd { command: String },
}

/// A single phase in a [`Workflow`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Phase {
    pub id: PhaseId,
    pub name: String,
    pub action: PhaseAction,
    /// When true, a ticket dropped into this phase starts playing immediately.
    pub auto_play: bool,
}

/// An ordered set of phases a ticket flows through.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    pub phases: Vec<Phase>,
}

impl Workflow {
    /// The hardcoded default workflow.
    ///
    /// Phases are hardcoded but fully modeled, so extending a board is a data
    /// change (add a `Phase`) rather than a code change.
    pub fn default_workflow() -> Self {
        Self {
            phases: vec![
                Phase {
                    id: PhaseId::new("backlog"),
                    name: "Backlog".into(),
                    action: PhaseAction::None,
                    auto_play: false,
                },
                Phase {
                    id: PhaseId::new("ready"),
                    name: "Ready".into(),
                    action: PhaseAction::None,
                    auto_play: false,
                },
                Phase {
                    id: PhaseId::new("coding"),
                    name: "Coding".into(),
                    action: PhaseAction::StartAgent {
                        agent_ids: vec!["architect".into()],
                    },
                    auto_play: true,
                },
                Phase {
                    id: PhaseId::new("testing"),
                    name: "Testing".into(),
                    action: PhaseAction::RunCmd {
                        command: "cargo test".into(),
                    },
                    auto_play: true,
                },
                Phase {
                    id: PhaseId::new("done"),
                    name: "Done".into(),
                    action: PhaseAction::None,
                    auto_play: false,
                },
            ],
        }
    }

    /// Look up a phase by id.
    pub fn phase(&self, id: &PhaseId) -> Option<&Phase> {
        self.phases.iter().find(|p| &p.id == id)
    }

    /// Where started work lands: the first phase that does something when
    /// played (today `coding`), or `None` if no phase has an action.
    pub fn entry_phase(&self) -> Option<&Phase> {
        self.phases.iter().find(|p| p.action != PhaseAction::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_workflow_has_phases_and_lookup_works() {
        let wf = Workflow::default_workflow();
        assert_eq!(wf.phases.len(), 5);
        assert_eq!(wf.phase(&PhaseId::new("coding")).unwrap().name, "Coding");
        assert!(wf.phase(&PhaseId::new("coding")).unwrap().auto_play);
        assert!(wf.phase(&PhaseId::new("missing")).is_none());
    }

    #[test]
    fn the_entry_phase_is_the_first_phase_with_an_action() {
        let wf = Workflow::default_workflow();
        assert_eq!(wf.entry_phase().unwrap().id, PhaseId::new("coding"));
    }

    #[test]
    fn a_workflow_without_actions_has_no_entry_phase() {
        let wf = Workflow {
            phases: vec![Phase {
                id: PhaseId::new("backlog"),
                name: "Backlog".into(),
                action: PhaseAction::None,
                auto_play: false,
            }],
        };
        assert!(wf.entry_phase().is_none());
    }

    #[test]
    fn coding_phase_starts_an_agent() {
        let wf = Workflow::default_workflow();
        let coding = wf.phase(&PhaseId::new("coding")).unwrap();
        assert_eq!(
            coding.action,
            PhaseAction::StartAgent {
                agent_ids: vec!["architect".into()]
            }
        );
    }
}
