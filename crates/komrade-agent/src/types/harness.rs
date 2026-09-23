//! Harnesses: the programs that run an agent.

use serde::{Deserialize, Serialize};

use crate::ShellCommand;
use crate::types::Agent;

/// The program that runs an agent, turning its definition into a command.
///
/// This is the extension seam for other agent CLIs: a new harness is a new
/// variant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Harness {
    /// Claude Code, the `claude` CLI.
    #[default]
    ClaudeCode,
}

impl Harness {
    /// The command that runs `agent` on `prompt`.
    pub fn command(self, agent: &Agent, prompt: &str) -> ShellCommand {
        match self {
            Self::ClaudeCode => claude_code(agent, prompt),
        }
    }
}

fn claude_code(agent: &Agent, prompt: &str) -> ShellCommand {
    let tools: Vec<&str> = agent.tools.iter().map(|t| t.as_str()).collect();
    let system_prompt = agent.prompt.as_str().trim();
    ShellCommand::new("claude")
        .opt("--model", agent.model.as_ref().map(|m| m.as_str()))
        .opt(
            "--allowedTools",
            (!tools.is_empty()).then(|| tools.join(",")),
        )
        .opt(
            "--append-system-prompt",
            (!system_prompt.is_empty()).then_some(system_prompt),
        )
        .arg(prompt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_code_runs_the_agent_definition() {
        let agent = Agent::new("coder")
            .model("opus")
            .tools("Read, Edit")
            .prompt("You write code.");
        assert_eq!(
            Harness::ClaudeCode.command(&agent, "fix it").to_string(),
            "claude --model opus --allowedTools Read,Edit \
             --append-system-prompt 'You write code.' 'fix it'"
        );
    }

    #[test]
    fn claude_code_leaves_out_what_the_agent_does_not_set() {
        let agent = Agent::new("coder");
        assert_eq!(
            Harness::ClaudeCode.command(&agent, "fix it").to_string(),
            "claude 'fix it'"
        );
    }

    #[test]
    fn parses_from_kebab_case() {
        let harness: Harness = serde_yaml::from_str("claude-code").unwrap();
        assert_eq!(harness, Harness::ClaudeCode);
    }
}
