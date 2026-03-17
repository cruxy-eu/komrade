use std::io::Read;

use serde::Deserialize;
use thiserror::Error;

use crate::agent::{AgentIdentity, AgentModel, AgentPrompt, AgentSpec, AgentTag, AgentTool, Tags};

#[derive(Error, Debug)]
pub enum AgentParseError {
    #[error("missing frontmatter delimiters")]
    MissingFrontmatter,

    #[error("invalid frontmatter YAML")]
    InvalidYaml(#[from] serde_yaml::Error),

    #[error("failed to read input")]
    ReadFailed(#[from] std::io::Error),
}

/// Parses raw input into an `AgentSpec`.
pub trait AgentParser {
    fn parse<R: Read>(&self, input: R) -> Result<AgentSpec, AgentParseError>;
}

/// Parses agent markdown files with YAML frontmatter.
pub struct MarkdownAgentParser;

impl AgentParser for MarkdownAgentParser {
    fn parse<R: Read>(&self, mut input: R) -> Result<AgentSpec, AgentParseError> {
        let mut content = String::new();
        input.read_to_string(&mut content)?;
        parse_markdown(&content)
    }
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

fn parse_markdown(content: &str) -> Result<AgentSpec, AgentParseError> {
    let (frontmatter, body) = split_frontmatter(content)?;
    let fm: AgentFrontmatter = serde_yaml::from_str(frontmatter)?;

    Ok(AgentSpec {
        identity: fm.identity,
        description: fm.description,
        model: fm.model,
        tools: fm.tools,
        tags: Tags::new(fm.tags),
        prompt: AgentPrompt::from(body),
    })
}

/// Splits markdown content into (frontmatter, body) by `---` delimiters.
fn split_frontmatter(content: &str) -> Result<(&str, &str), AgentParseError> {
    let trimmed = content.trim_start();
    let rest = trimmed
        .strip_prefix("---")
        .ok_or(AgentParseError::MissingFrontmatter)?;
    let end = rest
        .find("\n---")
        .ok_or(AgentParseError::MissingFrontmatter)?;
    let frontmatter = rest[..end].trim();
    let body = rest[end + 4..].trim();
    Ok((frontmatter, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_full_agent() {
        let content = r#"---
identity:
  name: Bob
  emoji: hammer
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
        let spec = MarkdownAgentParser.parse(content.as_bytes()).unwrap();
        assert_eq!(spec.identity.name.as_str(), "Bob");
        assert_eq!(spec.identity.role.as_str(), "Software Architect");
        assert_eq!(spec.description, "Designs system architecture");
        assert_eq!(spec.identity.emoji, crate::agent::Emoji::Hammer);
        assert_eq!(spec.model, Some(crate::agent::AgentModel::Opus));
        assert_eq!(spec.tools.len(), 2);
        assert_eq!(spec.tools[0].as_str(), "Read");
        assert_eq!(spec.tools[1].as_str(), "Grep");
        assert!(spec.tags.contains(&AgentTag::from("design")));
        assert!(spec.tags.contains(&AgentTag::from("review")));
        assert!(spec.prompt.as_str().contains("senior software architect"));
        assert!(spec.prompt.as_str().contains("clean design"));
    }

    #[test]
    fn parse_minimal_agent() {
        let content = r#"---
identity:
  name: Eve
  emoji: sparkles
  role: Assistant
---
You help.
"#;
        let spec = MarkdownAgentParser.parse(content.as_bytes()).unwrap();
        assert_eq!(spec.identity.name.as_str(), "Eve");
        assert_eq!(spec.description, "");
        assert!(spec.model.is_none());
        assert!(spec.tools.is_empty());
        assert!(spec.tags.is_empty());
        assert_eq!(spec.prompt.as_str(), "You help.");
    }

    #[test]
    fn parse_empty_body() {
        let content = r#"---
identity:
  name: Eve
  emoji: sparkles
  role: Assistant
---
"#;
        let spec = MarkdownAgentParser.parse(content.as_bytes()).unwrap();
        assert_eq!(spec.prompt.as_str(), "");
    }

    #[test]
    fn parse_missing_frontmatter() {
        let content = "Just some text without delimiters.";
        let err = MarkdownAgentParser.parse(content.as_bytes()).unwrap_err();
        assert!(matches!(err, AgentParseError::MissingFrontmatter));
    }

    #[test]
    fn parse_invalid_yaml() {
        let content = "---\n[invalid yaml::::\n---\n";
        let err = MarkdownAgentParser.parse(content.as_bytes()).unwrap_err();
        assert!(matches!(err, AgentParseError::InvalidYaml(_)));
    }

    #[test]
    fn parse_body_preserves_whitespace() {
        let content = r#"---
identity:
  name: Eve
  emoji: sparkles
  role: Assistant
---
Line one.

  Indented line.

Line after blank.
"#;
        let spec = MarkdownAgentParser.parse(content.as_bytes()).unwrap();
        let body = spec.prompt.as_str();
        assert!(body.contains("\n\n  Indented line."));
        assert!(body.contains("\n\nLine after blank."));
    }

    #[test]
    fn spec_into_agent() {
        use crate::agent::AgentId;

        let content = r#"---
identity:
  name: Bob
  emoji: hammer
  role: Architect
---
Prompt.
"#;
        let spec = MarkdownAgentParser.parse(content.as_bytes()).unwrap();
        let agent = spec.into_agent(AgentId::from("architect"));
        assert_eq!(agent.id.as_str(), "architect");
        assert_eq!(agent.identity.name.as_str(), "Bob");
    }
}
