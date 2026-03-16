use std::fs::File;
use std::path::PathBuf;

use crate::agent::{Agent, AgentId};
use crate::loader::{AgentLoadError, AgentLoader};
use crate::parse::AgentParser;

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
    fn load<P: AgentParser>(&self, parser: &P) -> Result<Vec<Agent>, AgentLoadError> {
        let entries = std::fs::read_dir(&self.dir)?;
        let mut agents = Vec::new();

        for entry in entries {
            let entry = entry?;
            let path = entry.path();

            if path.extension().is_some_and(|ext| ext == "md") {
                let stem = path
                    .file_stem()
                    .expect("file with .md extension must have a stem")
                    .to_string_lossy();
                let id = AgentId::from(stem.as_ref());

                let file = File::open(&path)?;
                let spec = parser.parse(file).map_err(|source| AgentLoadError::Parse {
                    path: path.display().to_string(),
                    source,
                })?;

                agents.push(spec.into_agent(id));
            }
        }

        Ok(agents)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::parse::MarkdownAgentParser;

    fn agent_md(name: &str, role: &str) -> String {
        format!(
            "---\nidentity:\n  name: {name}\n  emoji: \"\u{2728}\"\n  role: {role}\n---\nYou are {name}.\n"
        )
    }

    #[test]
    fn loads_agents_from_directory() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("architect.md"),
            agent_md("Bob", "Architect"),
        )
        .unwrap();

        let loader = FsAgentLoader::new(dir.path());
        let agents = loader.load(&MarkdownAgentParser).unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].identity.name.as_str(), "Bob");
    }

    #[test]
    fn derives_id_from_filename_stem() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("my-agent.md"), agent_md("Alice", "Helper")).unwrap();

        let loader = FsAgentLoader::new(dir.path());
        let agents = loader.load(&MarkdownAgentParser).unwrap();
        assert_eq!(agents[0].id.as_str(), "my-agent");
    }

    #[test]
    fn skips_non_md_files() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("agent.md"), agent_md("Bob", "Architect")).unwrap();
        fs::write(dir.path().join("readme.txt"), "not an agent").unwrap();
        fs::write(dir.path().join("config.toml"), "[section]").unwrap();

        let loader = FsAgentLoader::new(dir.path());
        let agents = loader.load(&MarkdownAgentParser).unwrap();
        assert_eq!(agents.len(), 1);
    }

    #[test]
    fn empty_directory() {
        let dir = TempDir::new().unwrap();
        let loader = FsAgentLoader::new(dir.path());
        let agents = loader.load(&MarkdownAgentParser).unwrap();
        assert!(agents.is_empty());
    }

    #[test]
    fn nonexistent_directory_returns_error() {
        let loader = FsAgentLoader::new("/tmp/komrade-nonexistent-dir-test-42");
        let err = loader.load(&MarkdownAgentParser).unwrap_err();
        assert!(matches!(err, AgentLoadError::ReadDir(_)));
    }

    #[test]
    fn multiple_agents_loaded() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("a.md"), agent_md("Alice", "Helper")).unwrap();
        fs::write(dir.path().join("b.md"), agent_md("Bob", "Architect")).unwrap();
        fs::write(dir.path().join("c.md"), agent_md("Charlie", "Reviewer")).unwrap();

        let loader = FsAgentLoader::new(dir.path());
        let agents = loader.load(&MarkdownAgentParser).unwrap();
        assert_eq!(agents.len(), 3);
    }

    #[test]
    fn invalid_agent_file_returns_parse_error() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("bad.md"), "no frontmatter here").unwrap();

        let loader = FsAgentLoader::new(dir.path());
        let err = loader.load(&MarkdownAgentParser).unwrap_err();
        assert!(matches!(err, AgentLoadError::Parse { .. }));
    }
}
