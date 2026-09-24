//! Agent definitions read from markdown files in a list of directories.

use std::path::PathBuf;
use std::sync::Arc;

use futures::StreamExt;
use komrade_agent::{AgentLoader, FsAgentLoader};
use komrade_orchestrator::{AgentCatalog, Agents};

/// Agents defined as `<id>.md` files in a list of directories; a later
/// directory overrides an earlier one with the same agent id.
#[derive(Debug, Clone, Default)]
pub struct AgentDirs {
    dirs: Arc<Vec<PathBuf>>,
}

impl AgentDirs {
    pub fn new(dirs: Vec<PathBuf>) -> Self {
        Self {
            dirs: Arc::new(dirs),
        }
    }
}

impl AgentCatalog for AgentDirs {
    async fn agents(&self) -> Agents {
        let mut agents = Vec::new();
        for dir in self.dirs.iter().filter(|dir| dir.is_dir()) {
            let mut loaded = FsAgentLoader::new(dir).load();
            while let Some(agent) = loaded.next().await {
                match agent {
                    Ok(agent) => agents.push(agent),
                    Err(err) => {
                        tracing::warn!(dir = %dir.display(), error = ?err, "skipping agent")
                    }
                }
            }
        }
        agents.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_agent(dir: &std::path::Path, id: &str, model: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join(format!("{id}.md")),
            format!("---\nmodel: {model}\n---\nYou write code.\n"),
        )
        .unwrap();
    }

    #[tokio::test]
    async fn later_directories_override_earlier_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("user");
        let repo = tmp.path().join("repo");
        write_agent(&user, "coder", "sonnet");
        write_agent(&repo, "coder", "opus");
        write_agent(&user, "reviewer", "haiku");

        let agents = AgentDirs::new(vec![user, repo, tmp.path().join("missing")])
            .agents()
            .await;

        let coder = agents.get("coder").unwrap();
        assert_eq!(coder.model, Some(komrade_agent::AgentModel::from("opus")));
        assert!(agents.get("reviewer").is_some());
    }
}
