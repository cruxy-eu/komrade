use crate::Error;
use komrade_core::{Registry, SessionNode};

pub fn tree_sessions() -> Result<(), Error> {
    let registry = Registry::new()?;
    let tree = registry.tree()?;

    if tree.is_empty() {
        println!("No sessions found");
        return Ok(());
    }

    // Separate orphans (roots with origin but no parent in registry) from true roots
    let (orphans, roots): (Vec<_>, Vec<_>) = tree
        .roots
        .iter()
        .partition(|n| n.origin_worktree().is_some());

    // Print true roots first (sessions without origin.worktree)
    if !roots.is_empty() {
        print_nodes(&roots, "", false);
    }

    // Print orphans
    if !orphans.is_empty() {
        if !roots.is_empty() {
            println!();
        }
        println!("(orphans)");
        print_nodes(&orphans, "", true);
    }

    Ok(())
}

/// Print nodes with box-drawing characters
fn print_nodes(nodes: &[&SessionNode], prefix: &str, is_orphan: bool) {
    for (i, node) in nodes.iter().enumerate() {
        let is_last = i == nodes.len() - 1;
        let connector = if is_last { "└── " } else { "├── " };

        let dir_name = node.session.dir_name().unwrap_or("-");
        let branch_info = format!("({})", node.session.branch);
        let origin_info = if is_orphan {
            node.origin_branch()
                .map(|b| format!(" from {}", b))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let stale_indicator = if !node.session.path.exists() {
            " [stale]"
        } else {
            ""
        };

        println!(
            "{}{}{}{} {}{}",
            prefix, connector, dir_name, stale_indicator, branch_info, origin_info
        );

        // Recursively print children
        if !node.children.is_empty() {
            let child_prefix = if is_last {
                format!("{}    ", prefix)
            } else {
                format!("{}│   ", prefix)
            };
            let children_refs: Vec<_> = node.children.iter().collect();
            print_nodes(&children_refs, &child_prefix, false);
        }
    }
}
