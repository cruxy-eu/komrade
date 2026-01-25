use crate::cmd::global::{GlobalArgs, HasGlobalArgs};
use crate::cmd::CmdError;
use clap::Args;
use komrade_core::prelude::*;
use komrade_core::SessionNode;

/// Arguments for the tree command.
#[derive(Args)]
pub struct TreeArgs {
    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for TreeArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub fn tree(args: TreeArgs) -> Result<(), CmdError> {
    let _ = &args.global; // Available for future use
    let registry = match Registry::new() {
        Ok(r) => r,
        Err(e) => bail!(CmdError::failed(e.to_string())),
    };
    let tree = match registry.tree() {
        Ok(t) => t,
        Err(e) => bail!(CmdError::failed(e.to_string())),
    };

    if tree.is_empty() {
        println!("No sessions found");
        return Ok(());
    }

    // Separate orphans (roots that have a parent set but parent not in registry) from true roots
    let (orphans, roots): (Vec<_>, Vec<_>) =
        tree.roots.iter().partition(|n| n.session.parent.is_some());

    // Print true roots first (sessions without parent)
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

        let path = node.session.short_path();
        let branch_info = format!("({})", node.session.branch);
        let orphan_info = if is_orphan {
            node.session
                .parent
                .as_ref()
                .map(|p| format!(" (parent: {})", &p.as_str()[..8.min(p.as_str().len())]))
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
            prefix, connector, path, stale_indicator, branch_info, orphan_info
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
