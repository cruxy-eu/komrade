use std::io::Read;
use std::path::PathBuf;

use futures::stream::BoxStream;
use futures::stream::{self, StreamExt};
use serde::Deserialize;
use thiserror::Error;

use crate::prelude::*;

#[derive(Error, Debug)]
pub enum AgentLoadError {
    #[error("failed to read agent directory")]
    ReadDirFailed,

    #[error("failed to read agent file '{0}'")]
    ReadFileFailed(String),

    #[error("failed to parse agent file '{0}'")]
    ParseFailed(String),
}

#[derive(Error, Debug)]
pub enum AgentParseError {
    #[error("missing frontmatter delimiters")]
    MissingFrontmatter,

    #[error("invalid frontmatter YAML")]
    InvalidYaml,

    #[error("failed to read input")]
    ReadFailed,
}

/// A stream of agents produced by a loader.
pub type AgentStream = BoxStream<'static, Result<Agent, AgentLoadError>>;

/// Loads agent definitions from a source.
pub trait AgentLoader {
    fn load(&self) -> AgentStream;
}

/// Parsed agent markdown content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentMarkdown {
    pub identity: AgentIdentity,
    pub description: Option<String>,
    pub model: Option<AgentModel>,
    pub harness: Harness,
    pub tools: Tools,
    pub tags: Tags,
    pub prompt: AgentPrompt,
}

impl AgentMarkdown {
    /// Attaches an id to produce a full `Agent`.
    pub fn into_agent(self, id: AgentId) -> Agent {
        Agent {
            id,
            identity: self.identity,
            description: self.description,
            model: self.model,
            harness: self.harness,
            tools: self.tools,
            tags: self.tags,
            prompt: self.prompt,
        }
    }

    /// Parses agent markdown with YAML frontmatter.
    pub fn parse<R: Read>(mut input: R) -> Result<Self, AgentParseError> {
        let mut content = String::new();
        input
            .read_to_string(&mut content)
            .or_raise(|| AgentParseError::ReadFailed)?;
        let (frontmatter, body) = split_frontmatter(&content)?;
        let fm: AgentFrontmatter =
            serde_yaml::from_str(frontmatter).or_raise(|| AgentParseError::InvalidYaml)?;

        Ok(Self {
            identity: fm.identity,
            description: fm.description,
            model: fm.model,
            harness: fm.harness,
            tools: Tools::from(fm.tools),
            tags: Tags::new(fm.tags),
            prompt: AgentPrompt::from(body),
        })
    }
}

#[derive(Deserialize)]
struct AgentFrontmatter {
    #[serde(default)]
    identity: AgentIdentity,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    model: Option<AgentModel>,
    #[serde(default)]
    harness: Harness,
    #[serde(default)]
    tools: Vec<AgentTool>,
    #[serde(default)]
    tags: Vec<Tag>,
}

/// Splits markdown content into (frontmatter, body) by `---` delimiters.
fn split_frontmatter(content: &str) -> Result<(&str, &str), AgentParseError> {
    let trimmed = content.trim_start();
    let rest = trimmed
        .strip_prefix("---")
        .ok_or_raise(|| AgentParseError::MissingFrontmatter)?;
    let end = rest
        .find("\n---")
        .ok_or_raise(|| AgentParseError::MissingFrontmatter)?;
    let frontmatter = rest[..end].trim();
    let body = rest[end + 4..].trim();
    Ok((frontmatter, body))
}

/// Loads agents from markdown files in a directory.
pub struct FsAgentLoader {
    dir: PathBuf,
}

impl FsAgentLoader {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }
}

impl AgentLoader for FsAgentLoader {
    fn load(&self) -> AgentStream {
        let dir = self.dir.clone();
        let s = stream::once(async move {
            let mut entries = tokio::fs::read_dir(&dir)
                .await
                .or_raise(|| AgentLoadError::ReadDirFailed)?;

            let mut agents = Vec::new();
            while let Some(entry) = entries
                .next_entry()
                .await
                .or_raise(|| AgentLoadError::ReadDirFailed)?
            {
                let path = entry.path();
                if path.extension().is_none_or(|ext| ext != "md") {
                    continue;
                }

                let stem = path
                    .file_stem()
                    .expect("file with .md extension must have a stem")
                    .to_string_lossy();
                let id = AgentId::from(stem.as_ref());

                let file = match std::fs::File::open(&path) {
                    Ok(f) => f,
                    Err(e) => {
                        let path_str = path.display().to_string();
                        agents.push(Err(e
                            .raise()
                            .raise(AgentLoadError::ReadFileFailed(path_str))));
                        continue;
                    }
                };

                match AgentMarkdown::parse(file) {
                    Ok(md) => agents.push(Ok(md.into_agent(id))),
                    Err(e) => {
                        let path_str = path.display().to_string();
                        agents.push(Err(e.raise(AgentLoadError::ParseFailed(path_str))));
                    }
                }
            }

            Ok(stream::iter(agents))
        })
        .flat_map(|result| match result {
            Ok(s) => s.boxed(),
            Err(e) => stream::once(async move { Err(e) }).boxed(),
        });

        Box::pin(s)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use futures::TryStreamExt;
    use tempfile::TempDir;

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
        let md = AgentMarkdown::parse(content.as_bytes()).unwrap();
        assert_eq!(md.identity.name.unwrap().as_str(), "Bob");
        assert_eq!(md.identity.role.unwrap().as_str(), "Software Architect");
        assert_eq!(
            md.description,
            Some("Designs system architecture".to_string())
        );
        assert_eq!(md.identity.emoji, Some(Emoji::Hammer));
        assert_eq!(md.model, Some(AgentModel::from("opus")));
        assert_eq!(md.harness, Harness::ClaudeCode);
        assert_eq!(md.tools.len(), 2);
        assert_eq!(md.tools[0].as_str(), "Read");
        assert_eq!(md.tools[1].as_str(), "Grep");
        assert!(md.tags.contains(&Tag::from("design")));
        assert!(md.tags.contains(&Tag::from("review")));
        assert!(md.prompt.as_str().contains("senior software architect"));
        assert!(md.prompt.as_str().contains("clean design"));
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
        let md = AgentMarkdown::parse(content.as_bytes()).unwrap();
        assert_eq!(md.identity.name.unwrap().as_str(), "Eve");
        assert!(md.description.is_none());
        assert!(md.model.is_none());
        assert!(md.tools.is_empty());
        assert!(md.tags.is_empty());
        assert_eq!(md.prompt.as_str(), "You help.");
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
        let md = AgentMarkdown::parse(content.as_bytes()).unwrap();
        assert_eq!(md.prompt.as_str(), "");
    }

    #[test]
    fn parse_missing_frontmatter() {
        let content = "Just some text without delimiters.";
        let err = AgentMarkdown::parse(content.as_bytes()).unwrap_err();
        assert!(matches!(*err, AgentParseError::MissingFrontmatter));
    }

    #[test]
    fn parse_invalid_yaml() {
        let content = "---\n[invalid yaml::::\n---\n";
        let err = AgentMarkdown::parse(content.as_bytes()).unwrap_err();
        assert!(matches!(*err, AgentParseError::InvalidYaml));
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
        let md = AgentMarkdown::parse(content.as_bytes()).unwrap();
        let body = md.prompt.as_str();
        assert!(body.contains("\n\n  Indented line."));
        assert!(body.contains("\n\nLine after blank."));
    }

    fn agent_md(name: &str, role: &str) -> String {
        format!(
            "\
---
identity:
  name: {name}
  emoji: sparkles
  role: {role}
---
You are {name}.
"
        )
    }

    #[tokio::test]
    async fn loads_agents_from_directory() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("architect.md"),
            agent_md("Bob", "Architect"),
        )
        .unwrap();

        let loader = FsAgentLoader::new(dir.path());
        let agents: Vec<_> = loader.load().try_collect().await.unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].identity.name.as_ref().unwrap().as_str(), "Bob");
    }

    #[tokio::test]
    async fn derives_id_from_filename_stem() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("my-agent.md"), agent_md("Alice", "Helper")).unwrap();

        let loader = FsAgentLoader::new(dir.path());
        let agents: Vec<_> = loader.load().try_collect().await.unwrap();
        assert_eq!(agents[0].id.as_str(), "my-agent");
    }

    #[tokio::test]
    async fn skips_non_md_files() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("agent.md"), agent_md("Bob", "Architect")).unwrap();
        fs::write(dir.path().join("readme.txt"), "not an agent").unwrap();
        fs::write(dir.path().join("config.toml"), "[section]").unwrap();

        let loader = FsAgentLoader::new(dir.path());
        let agents: Vec<_> = loader.load().try_collect().await.unwrap();
        assert_eq!(agents.len(), 1);
    }

    #[tokio::test]
    async fn empty_directory() {
        let dir = TempDir::new().unwrap();
        let loader = FsAgentLoader::new(dir.path());
        let agents: Vec<_> = loader.load().try_collect().await.unwrap();
        assert!(agents.is_empty());
    }

    #[tokio::test]
    async fn nonexistent_directory_returns_error() {
        let loader = FsAgentLoader::new("/tmp/komrade-nonexistent-dir-test-42");
        let results: Vec<_> = loader.load().collect().await;
        assert_eq!(results.len(), 1);
        assert!(results[0].is_err());
    }

    #[tokio::test]
    async fn multiple_agents_loaded() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("a.md"), agent_md("Alice", "Helper")).unwrap();
        fs::write(dir.path().join("b.md"), agent_md("Bob", "Architect")).unwrap();
        fs::write(dir.path().join("c.md"), agent_md("Charlie", "Reviewer")).unwrap();

        let loader = FsAgentLoader::new(dir.path());
        let agents: Vec<_> = loader.load().try_collect().await.unwrap();
        assert_eq!(agents.len(), 3);
    }

    #[tokio::test]
    async fn streams_parse_errors_for_invalid_files() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("good.md"), agent_md("Bob", "Architect")).unwrap();
        fs::write(dir.path().join("bad.md"), "no frontmatter here").unwrap();

        let loader = FsAgentLoader::new(dir.path());
        let results: Vec<_> = loader.load().collect().await;
        assert_eq!(results.len(), 2);

        let ok_count = results.iter().filter(|r| r.is_ok()).count();
        let err_count = results.iter().filter(|r| r.is_err()).count();
        assert_eq!(ok_count, 1);
        assert_eq!(err_count, 1);

        let err = results
            .iter()
            .find(|r| r.is_err())
            .unwrap()
            .as_ref()
            .unwrap_err();
        assert!(matches!(**err, AgentLoadError::ParseFailed(_)));
    }
}
