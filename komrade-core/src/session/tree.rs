use super::Session;
use crate::worktree::{OriginError, WorktreeOrigin};
use std::collections::HashMap;
use std::path::PathBuf;

/// A node in the session tree
#[derive(Debug, Clone)]
pub struct SessionNode {
    /// The session data
    pub session: Session,
    /// Origin information (branch this was created from, parent worktree path)
    pub origin: Option<WorktreeOrigin>,
    /// Child sessions that were created from this one
    pub children: Vec<SessionNode>,
}

impl SessionNode {
    /// Create a new node without children
    pub fn new(session: Session, origin: Option<WorktreeOrigin>) -> Self {
        Self {
            session,
            origin,
            children: Vec::new(),
        }
    }

    /// Get the origin branch name if available
    pub fn origin_branch(&self) -> Option<&str> {
        self.origin.as_ref().map(|o| o.origin.branch.as_str())
    }

    /// Get the origin worktree path if available
    pub fn origin_worktree(&self) -> Option<&str> {
        self.origin
            .as_ref()
            .and_then(|o| o.origin.worktree.as_deref())
    }
}

/// A tree structure of all sessions, with orphans as roots
#[derive(Debug)]
pub struct SessionTree {
    /// Root nodes (sessions without a parent in the registry, i.e., orphans)
    pub roots: Vec<SessionNode>,
}

impl SessionTree {
    /// Build a tree from a list of sessions
    ///
    /// Sessions are linked based on their origin.worktree field.
    /// Sessions whose parent is not in the registry become root nodes (orphans).
    pub fn build(sessions: Vec<Session>) -> Result<Self, OriginError> {
        if sessions.is_empty() {
            return Ok(Self { roots: Vec::new() });
        }

        // Load origin info for each session and create nodes
        let mut nodes: HashMap<PathBuf, SessionNode> = HashMap::new();
        let mut parent_map: HashMap<PathBuf, PathBuf> = HashMap::new();

        for session in sessions {
            let origin = WorktreeOrigin::read(&session.path)?;
            let canonical_path = session
                .path
                .canonicalize()
                .unwrap_or_else(|_| session.path.clone());

            // Determine parent path from origin.worktree
            if let Some(ref origin_info) = origin {
                if let Some(ref worktree_path) = origin_info.origin.worktree {
                    let parent_path = resolve_origin_path(&session.path, worktree_path);
                    if let Some(parent) = parent_path {
                        parent_map.insert(canonical_path.clone(), parent);
                    }
                }
            }

            nodes.insert(canonical_path, SessionNode::new(session, origin));
        }

        // Build parent-child relationships
        // First, identify which nodes are children (have a parent in nodes)
        let child_paths: Vec<PathBuf> = parent_map
            .iter()
            .filter(|(_, parent)| nodes.contains_key(*parent))
            .map(|(child, _)| child.clone())
            .collect();

        // Move children to their parents
        for child_path in child_paths {
            if let Some(parent_path) = parent_map.get(&child_path) {
                if let Some(child_node) = nodes.remove(&child_path) {
                    if let Some(parent_node) = nodes.get_mut(parent_path) {
                        parent_node.children.push(child_node);
                    }
                }
            }
        }

        // Sort children by directory name
        for node in nodes.values_mut() {
            sort_children_recursive(node);
        }

        // Remaining nodes are roots (orphans)
        let mut roots: Vec<SessionNode> = nodes.into_values().collect();

        // Sort roots by directory name
        roots.sort_by(|a, b| {
            a.session
                .dir_name()
                .unwrap_or("")
                .cmp(b.session.dir_name().unwrap_or(""))
        });

        Ok(Self { roots })
    }

    /// Check if the tree is empty
    pub fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    /// Get the total number of sessions in the tree
    pub fn len(&self) -> usize {
        fn count_recursive(node: &SessionNode) -> usize {
            1 + node.children.iter().map(count_recursive).sum::<usize>()
        }
        self.roots.iter().map(count_recursive).sum()
    }
}

/// Sort children recursively by directory name
fn sort_children_recursive(node: &mut SessionNode) {
    node.children.sort_by(|a, b| {
        a.session
            .dir_name()
            .unwrap_or("")
            .cmp(b.session.dir_name().unwrap_or(""))
    });
    for child in &mut node.children {
        sort_children_recursive(child);
    }
}

/// Resolve an origin worktree path (which may be relative) to an absolute path
fn resolve_origin_path(session_path: &std::path::Path, origin_worktree: &str) -> Option<PathBuf> {
    let origin_path = PathBuf::from(origin_worktree);

    if origin_path.is_absolute() {
        origin_path.canonicalize().ok()
    } else {
        // Relative path: resolve from session directory
        session_path.join(&origin_path).canonicalize().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use tempfile::tempdir;

    fn make_session(path: &std::path::Path, branch: &str) -> Session {
        Session::with_id(
            ulid::Ulid::new().to_string().to_lowercase(),
            path.to_path_buf(),
            branch.to_string(),
            format!("test {}", branch),
            Utc::now(),
        )
    }

    #[test]
    fn test_empty_tree() {
        let tree = SessionTree::build(vec![]).unwrap();
        assert!(tree.is_empty());
        assert_eq!(tree.len(), 0);
    }

    #[test]
    fn test_single_session_becomes_root() {
        let dir = tempdir().unwrap();
        let session = make_session(dir.path(), "feat/test");

        let tree = SessionTree::build(vec![session]).unwrap();
        assert_eq!(tree.roots.len(), 1);
        assert_eq!(tree.len(), 1);
    }

    #[test]
    fn test_sessions_without_origin_link_are_roots() {
        let dir = tempdir().unwrap();
        let session_a = make_session(&dir.path().join("a"), "feat/a");
        let session_b = make_session(&dir.path().join("b"), "feat/b");

        // Create the directories
        std::fs::create_dir_all(&dir.path().join("a")).unwrap();
        std::fs::create_dir_all(&dir.path().join("b")).unwrap();

        let tree = SessionTree::build(vec![session_a, session_b]).unwrap();
        assert_eq!(tree.roots.len(), 2);
        assert_eq!(tree.len(), 2);
    }

    #[test]
    fn test_sessions_with_origin_link_form_tree() {
        let dir = tempdir().unwrap();
        let parent_path = dir.path().join("parent");
        let child_path = dir.path().join("child");

        std::fs::create_dir_all(&parent_path).unwrap();
        std::fs::create_dir_all(&child_path).unwrap();

        let parent_session = make_session(&parent_path, "main");
        let child_session = make_session(&child_path, "feat/child");

        // Write origin file for child pointing to parent
        let origin = WorktreeOrigin::new(&child_session.id, "main", Some("../parent".to_string()));
        origin.write(&child_path).unwrap();

        let tree = SessionTree::build(vec![parent_session, child_session]).unwrap();

        // Should have one root (parent) with one child
        assert_eq!(tree.roots.len(), 1);
        assert_eq!(tree.len(), 2);
        assert_eq!(tree.roots[0].children.len(), 1);
        assert_eq!(tree.roots[0].session.branch, "main");
        assert_eq!(tree.roots[0].children[0].session.branch, "feat/child");
    }
}
