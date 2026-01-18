use crate::table::Table;
use crate::Error;
use komrade_core::{ListOpts, Registry};

pub fn prune_sessions(dry_run: bool) -> Result<(), Error> {
    let registry = Registry::new()?;

    // Get all sessions including stale ones
    let sessions = registry.list(ListOpts::new().include_stale(true))?;

    // Filter for stale sessions (worktree path doesn't exist)
    let stale: Vec<_> = sessions
        .into_iter()
        .filter(|s| !s.path.exists())
        .collect();

    if stale.is_empty() {
        println!("No stale sessions found.");
        return Ok(());
    }

    // Show table of stale sessions
    let mut table = Table::new().headers(vec!["ID", "DIR", "BRANCH"]);
    for session in &stale {
        table = table.row(vec![
            session.short_id().to_string(),
            session.dir_name().unwrap_or("-").to_string(),
            session.branch.clone(),
        ]);
    }
    table.print();

    if dry_run {
        println!(
            "\nWould prune {} session(s). Run without --dry-run to remove.",
            stale.len()
        );
        return Ok(());
    }

    for session in &stale {
        registry.remove(&session.id)?;
    }
    println!("\nPruned {} session(s).", stale.len());

    Ok(())
}
