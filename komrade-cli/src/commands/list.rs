use crate::table::Table;
use crate::Error;
use komrade_core::Registry;

pub fn list_sessions() -> Result<(), Error> {
    let registry = Registry::new()?;
    let sessions = registry.list()?;

    if sessions.is_empty() {
        println!("No sessions found");
        return Ok(());
    }

    let mut table = Table::new().headers(vec!["ID", "DIR", "BRANCH", "PROMPT"]);
    for session in sessions {
        table = table.row(vec![
            session.short_id().to_string(),
            session.dir_name().unwrap_or("-").to_string(),
            session.branch.clone(),
            format!("\"{}\"", session.prompt),
        ]);
    }
    table.print();

    Ok(())
}
