use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use clap::Args;
use komrade_check_git::DiffCheck;
use komrade_core::SessionNode;
use komrade_core::prelude::*;
use komrade_core::status::{CheckRegistry, StatusValue};

/// Arguments for the tree command.
#[derive(Args)]
pub struct TreeArgs {
    /// Skip running status checks
    #[arg(long)]
    pub skip_checks: bool,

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
    let registry = Registry::new().or_raise(|| CmdError::failed("Failed to construct registry"))?;

    let tree = registry
        .tree()
        .or_raise(|| CmdError::failed("Failed to get tree"))?;

    if tree.is_empty() {
        println!("No sessions found");
        return Ok(());
    }

    // Build check registry if checks enabled
    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;
    let checks = if !args.skip_checks {
        if let Ok(git) = client.git() {
            let mut reg = CheckRegistry::new();
            reg.register(DiffCheck::new(git));
            Some(reg)
        } else {
            None
        }
    } else {
        None
    };

    // Separate orphans (roots that have a parent set but parent not in registry) from true roots
    let (orphans, roots): (Vec<_>, Vec<_>) =
        tree.roots.iter().partition(|n| n.session.parent.is_some());

    // Print true roots first (sessions without parent)
    if !roots.is_empty() {
        print_nodes(&roots, "", false, checks.as_ref());
    }

    // Print orphans
    if !orphans.is_empty() {
        if !roots.is_empty() {
            println!();
        }
        println!("(orphans)");
        print_nodes(&orphans, "", true, checks.as_ref());
    }

    Ok(())
}

/// Print nodes with box-drawing characters
fn print_nodes(
    nodes: &[&SessionNode],
    prefix: &str,
    is_orphan: bool,
    checks: Option<&CheckRegistry>,
) {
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

        // Run checks for non-stale sessions
        let diff_info = if node.session.path.exists() {
            if let Some(reg) = checks {
                let results = reg.run_all(&node.session);
                let formatted = format_diff_inline(&results);
                if formatted.is_empty() {
                    String::new()
                } else {
                    format!(" {}", formatted)
                }
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        println!(
            "{}{}{}{} {}{}{}",
            prefix, connector, path, stale_indicator, branch_info, orphan_info, diff_info
        );

        // Recursively print children
        if !node.children.is_empty() {
            let child_prefix = if is_last {
                format!("{}    ", prefix)
            } else {
                format!("{}│   ", prefix)
            };
            let children_refs: Vec<_> = node.children.iter().collect();
            print_nodes(&children_refs, &child_prefix, false, checks);
        }
    }
}

/// Format diff stats for inline display in tree.
fn format_diff_inline(results: &[komrade_core::status::CheckResult]) -> String {
    for result in results {
        if let Some(StatusValue::DiffStats(diff)) = result.data.get("diff") {
            if diff.lines_added == 0 && diff.lines_removed == 0 {
                return String::new();
            }
            return format!(
                "\x1b[32m+{}\x1b[0m \x1b[31m-{}\x1b[0m",
                diff.lines_added, diff.lines_removed
            );
        }
    }
    String::new()
}
