#![allow(clippy::collapsible_if)]

use super::{Session, SessionId};
use std::collections::HashMap;

/// A node in the session tree
#[derive(Debug, Clone)]
pub struct SessionNode {
    /// The session data
    pub session: Session,
    /// Child sessions that were created from this one
    pub children: Vec<SessionNode>,
}

impl SessionNode {
    /// Create a new node without children
    pub fn new(session: Session) -> Self {
        Self {
            session,
            children: Vec::new(),
        }
    }

    /// Get the parent session ID if this session has one
    pub fn parent_id(&self) -> Option<&SessionId> {
        self.session.parent.as_ref()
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
    /// Sessions are linked based on their `parent` field.
    /// Sessions whose parent is not in the registry become root nodes (orphans).
    pub fn build(sessions: Vec<Session>) -> Self {
        if sessions.is_empty() {
            return Self { roots: Vec::new() };
        }

        // Create nodes indexed by session ID
        let mut nodes: HashMap<SessionId, SessionNode> = HashMap::new();
        let mut parent_map: HashMap<SessionId, SessionId> = HashMap::new();

        for session in sessions {
            let id = session.id.clone();
            if let Some(ref parent_id) = session.parent {
                parent_map.insert(id.clone(), parent_id.clone());
            }
            nodes.insert(id, SessionNode::new(session));
        }

        // Build parent-child relationships
        // Identify which nodes are children (have a parent in nodes)
        let child_ids: Vec<SessionId> = parent_map
            .iter()
            .filter(|(_, parent)| nodes.contains_key(*parent))
            .map(|(child, _)| child.clone())
            .collect();

        // Move children to their parents
        for child_id in child_ids {
            if let Some(parent_id) = parent_map.get(&child_id) {
                if let Some(child_node) = nodes.remove(&child_id) {
                    if let Some(parent_node) = nodes.get_mut(parent_id) {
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

        Self { roots }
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn make_session(path: &std::path::Path, branch: &str) -> Session {
        Session::builder()
            .path(path)
            .branch(branch)
            .prompt(format!("test {}", branch))
            .build()
    }

    fn make_child_session(path: &std::path::Path, branch: &str, parent: &SessionId) -> Session {
        Session::builder()
            .path(path)
            .branch(branch)
            .prompt(format!("test {}", branch))
            .parent(parent.clone())
            .build()
    }

    #[test]
    fn test_empty_tree() {
        let tree = SessionTree::build(vec![]);
        assert!(tree.is_empty());
        assert_eq!(tree.len(), 0);
    }

    #[test]
    fn test_single_session_becomes_root() {
        let dir = tempdir().unwrap();
        let session = make_session(dir.path(), "feat/test");

        let tree = SessionTree::build(vec![session]);
        assert_eq!(tree.roots.len(), 1);
        assert_eq!(tree.len(), 1);
    }

    #[test]
    fn test_sessions_without_parent_are_roots() {
        let dir = tempdir().unwrap();
        let session_a = make_session(&dir.path().join("a"), "feat/a");
        let session_b = make_session(&dir.path().join("b"), "feat/b");

        let tree = SessionTree::build(vec![session_a, session_b]);
        assert_eq!(tree.roots.len(), 2);
        assert_eq!(tree.len(), 2);
    }

    #[test]
    fn test_sessions_with_parent_form_tree() {
        let dir = tempdir().unwrap();
        let parent_path = dir.path().join("parent");
        let child_path = dir.path().join("child");

        let parent_session = make_session(&parent_path, "main");
        let child_session = make_child_session(&child_path, "feat/child", &parent_session.id);

        let tree = SessionTree::build(vec![parent_session, child_session]);

        // Should have one root (parent) with one child
        assert_eq!(tree.roots.len(), 1);
        assert_eq!(tree.len(), 2);
        assert_eq!(tree.roots[0].children.len(), 1);
        assert_eq!(tree.roots[0].session.branch, "main");
        assert_eq!(tree.roots[0].children[0].session.branch, "feat/child");
    }

    #[test]
    fn test_orphan_child_becomes_root() {
        let dir = tempdir().unwrap();

        // Create a child session with a parent ID that doesn't exist in the tree
        let child_session = Session::builder()
            .path(dir.path().join("child"))
            .branch("feat/orphan")
            .parent("nonexistent-parent-id")
            .build();

        let tree = SessionTree::build(vec![child_session]);

        // Child with missing parent becomes a root
        assert_eq!(tree.roots.len(), 1);
        assert_eq!(tree.roots[0].session.branch, "feat/orphan");
    }
}
