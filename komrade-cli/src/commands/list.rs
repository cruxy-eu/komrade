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

    let mut table = Table::new().headers(vec!["ID", "DIR", "BRANCH", "STATUS", "PROMPT"]);
    for session in sessions {
        let status = if session.path.exists() {
            "ok".to_string()
        } else {
            "stale".to_string()
        };
        table = table.row(vec![
            session.short_id().to_string(),
            session.dir_name().unwrap_or("-").to_string(),
            session.branch.clone(),
            status,
            format!("\"{}\"", session.prompt),
        ]);
    }
    table.print();

    Ok(())
}
