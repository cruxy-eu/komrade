//! The workflow domain: the ordered phases a ticket moves through.
//!
//! A [`Workflow`] owns its [`Phase`]s.
//! A phase carries the behavior of *being in it* — the [`PhaseAction`] that
//! runs when a ticket plays, and whether entering it auto-plays.
//! The kanban board renders each phase as a lane, but a phase is a domain
//! concept independent of any view.

pub mod states;

use std::fmt;

/// Stable identifier for a [`Phase`] (e.g. `"coding"`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PhaseId(String);

impl PhaseId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

impl fmt::Display for PhaseId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What playing a ticket in a phase does.
///
/// This is the extension seam: new phase behaviors are new variants. `StartAgent`
/// and `RunCmd` are mocked today (see the kanban feature) — they log intent and
/// flip the ticket to `Running` rather than touching real sessions.
#[derive(Clone, Debug, PartialEq)]
pub enum PhaseAction {
    /// Playing does nothing but mark the ticket running.
    None,
    /// Start an agent session for the ticket, using the given agents.
    StartAgent { agent_ids: Vec<String> },
    /// Run a shell command (tests are just a command).
    RunCmd { command: String },
}

/// A single phase in a [`Workflow`].
#[derive(Clone, Debug, PartialEq)]
pub struct Phase {
    pub id: PhaseId,
    pub name: String,
    pub action: PhaseAction,
    /// When true, a ticket dropped into this phase starts playing immediately.
    pub auto_play: bool,
}

/// An ordered set of phases a ticket flows through.
#[derive(Clone, Debug, PartialEq)]
pub struct Workflow {
    pub phases: Vec<Phase>,
}

impl Workflow {
    /// The hardcoded default workflow.
    ///
    /// Phases are hardcoded but fully modeled, so extending the board is a data
    /// change (add a `Phase`) rather than a code change. The set below exercises
    /// every [`PhaseAction`] variant plus auto-play.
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
