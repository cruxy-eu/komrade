use crate::Error;
use crate::table::Table;
use komrade_core::{Client, ListOpts};

pub fn list() -> Result<(), Error> {
    let client = Client::new()?;
    let sessions = client.list_sessions(ListOpts::new().include_stale(true))?;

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
