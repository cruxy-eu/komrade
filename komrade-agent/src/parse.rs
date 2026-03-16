use serde::Deserialize;
use thiserror::Error;

use crate::agent::{
    Agent, AgentId, AgentIdentity, AgentModel, AgentPrompt, AgentTag, AgentTool,
};

#[derive(Error, Debug)]
pub enum AgentParseError {
    #[error("missing frontmatter delimiters")]
    MissingFrontmatter,

    #[error("invalid frontmatter YAML")]
    InvalidYaml(#[from] serde_yaml::Error),
}

#[derive(Deserialize)]
struct AgentFrontmatter {
    identity: AgentIdentity,
    #[serde(default)]
    description: String,
    #[serde(default)]
    model: Option<AgentModel>,
    #[serde(default)]
    tools: Vec<AgentTool>,
    #[serde(default)]
    tags: Vec<AgentTag>,
}

/// Splits markdown content into (frontmatter, body) by `---` delimiters.
fn split_frontmatter(content: &str) -> Option<(&str, &str)> {
    let trimmed = content.trim_start();
    let rest = trimmed.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    let frontmatter = rest[..end].trim();
    let body = rest[end + 4..].trim();
    Some((frontmatter, body))
}

/// Parses an agent markdown file into an `Agent`.
///
/// The file must start with YAML frontmatter delimited by `---`.
/// Everything after the closing delimiter is the agent's prompt.
pub fn parse_agent_markdown(id: AgentId, content: &str) -> Result<Agent, AgentParseError> {
    let (frontmatter, body) = split_frontmatter(content)
        .ok_or(AgentParseError::MissingFrontmatter)?;

    let fm: AgentFrontmatter = serde_yaml::from_str(frontmatter)?;

    Ok(Agent {
        id,
        identity: fm.identity,
        description: fm.description,
        model: fm.model,
        tools: fm.tools,
        tags: fm.tags,
        prompt: AgentPrompt::from(body),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_full_agent() {
        let content = r#"---
identity:
  name: Bob
  emoji: "\U0001F3D7\uFE0F"
  role: Software Architect
description: Designs system architecture
model: opus
tools:
  - Read
  - Grep
tags:
  - design
  - review
---
You are a senior software architect.

Focus on clean design.
"#;
        let agent = parse_agent_markdown(AgentId::from("architect"), content).unwrap();
        assert_eq!(agent.id.as_str(), "architect");
        assert_eq!(agent.identity.name.as_str(), "Bob");
        assert_eq!(agent.identity.role.as_str(), "Software Architect");
        assert_eq!(agent.description, "Designs system architecture");
        assert_eq!(agent.model.unwrap().as_str(), "opus");
        assert_eq!(agent.tools.len(), 2);
        assert_eq!(agent.tools[0].as_str(), "Read");
        assert_eq!(agent.tools[1].as_str(), "Grep");
        assert_eq!(agent.tags.len(), 2);
        assert_eq!(agent.tags[0].as_str(), "design");
        assert_eq!(agent.tags[1].as_str(), "review");
        assert!(agent.prompt.as_str().contains("senior software architect"));
        assert!(agent.prompt.as_str().contains("clean design"));
    }

    #[test]
    fn parse_minimal_agent() {
        let content = r#"---
identity:
  name: Eve
  emoji: "\u2728"
  role: Assistant
---
You help.
"#;
        let agent = parse_agent_markdown(AgentId::from("minimal"), content).unwrap();
        assert_eq!(agent.id.as_str(), "minimal");
        assert_eq!(agent.identity.name.as_str(), "Eve");
        assert_eq!(agent.description, "");
        assert!(agent.model.is_none());
        assert!(agent.tools.is_empty());
        assert!(agent.tags.is_empty());
        assert_eq!(agent.prompt.as_str(), "You help.");
    }

    #[test]
    fn parse_empty_body() {
        let content = r#"---
identity:
  name: Eve
  emoji: "\u2728"
  role: Assistant
---
"#;
        let agent = parse_agent_markdown(AgentId::from("empty"), content).unwrap();
        assert_eq!(agent.prompt.as_str(), "");
    }

    #[test]
    fn parse_missing_frontmatter() {
        let content = "Just some text without delimiters.";
        let err = parse_agent_markdown(AgentId::from("bad"), content).unwrap_err();
        assert!(matches!(err, AgentParseError::MissingFrontmatter));
    }

    #[test]
    fn parse_invalid_yaml() {
        let content = "---\n[invalid yaml::::\n---\n";
        let err = parse_agent_markdown(AgentId::from("bad"), content).unwrap_err();
        assert!(matches!(err, AgentParseError::InvalidYaml(_)));
    }

    #[test]
    fn parse_body_preserves_whitespace() {
        let content = r#"---
identity:
  name: Eve
  emoji: "\u2728"
  role: Assistant
---
Line one.

  Indented line.

Line after blank.
"#;
        let agent = parse_agent_markdown(AgentId::from("ws"), content).unwrap();
        let body = agent.prompt.as_str();
        assert!(body.contains("\n\n  Indented line."));
        assert!(body.contains("\n\nLine after blank."));
    }
}
