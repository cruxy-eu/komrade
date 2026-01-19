use crate::table::Table;
use crate::Error;
use komrade_core::{ListOpts, Registry};

pub fn list_sessions() -> Result<(), Error> {
    let registry = Registry::new()?;
    let sessions = registry.list(ListOpts::new().include_stale(true))?;

    if sessions.is_empty() {
        println!("No sessions found");
        return Ok(());
    }

    let mut table = Table::new().headers(vec!["ID", "PATH", "BRANCH", "STATUS", "PROMPT"]);
    for session in sessions {
        let status = if session.is_stale() { "stale" } else { "ok" };
        table = table.row(vec![
            session.short_id().to_string(),
            session.short_path(),
            session.branch.clone(),
            status.to_string(),
            format!("\"{}\"", session.prompt),
        ]);
    }
    table.print();

    Ok(())
}
