use komrade_kernel::PhaseId;
use serde::{Deserialize, Serialize};

/// What playing a ticket in a phase does, on the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PhaseActionDto {
    None,
    StartAgent { agent_ids: Vec<String> },
    RunCmd { command: String },
}

/// A workflow phase as shown to the console.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhaseView {
    pub id: PhaseId,
    pub name: String,
    pub action: PhaseActionDto,
    pub auto_play: bool,
}

/// The ordered phases a ticket flows through.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowView {
    pub phases: Vec<PhaseView>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workflow_view_roundtrip() {
        let view = WorkflowView {
            phases: vec![PhaseView {
                id: PhaseId::new("coding"),
                name: "Coding".into(),
                action: PhaseActionDto::StartAgent {
                    agent_ids: vec!["architect".into()],
                },
                auto_play: true,
            }],
        };
        let json = serde_json::to_string(&view).unwrap();
        let back: WorkflowView = serde_json::from_str(&json).unwrap();
        assert_eq!(back, view);
    }
}
