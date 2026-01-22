use crate::prompt;
use crate::Error;
use komrade_core::{Client, RemoveSessionError, RemoveSessionOpts};
use komrade_tmux::Window;

pub fn remove_session_cmd(query: Vec<String>, yes: bool, force: bool) -> Result<(), Error> {
    let query = query.join(" ");

    let opts = RemoveSessionOpts::default().force(force);
    let opts = if yes {
        opts
    } else {
        opts.confirm(|session| {
            let message = format!(
                "Remove session {} ({})?\n  Branch: {}\n  Path: {}",
                session.short_id(),
                session.dir_name().unwrap_or("-"),
                session.branch,
                session.path.display()
            );
            prompt::confirm(&message)
        })
    };

    let client = Client::new()?;
    let output = match client.remove_session(&query, opts) {
        Ok(output) => output,
        Err(RemoveSessionError::NotFound(q)) => {
            eprintln!("No session found matching '{}'", q);
            std::process::exit(1);
        }
        Err(RemoveSessionError::Ambiguous(q, sessions)) => {
            eprintln!("Multiple sessions match '{}'. Be more specific:", q);
            for s in sessions {
                eprintln!(
                    "  {} {} ({})",
                    s.short_id(),
                    s.dir_name().unwrap_or("-"),
                    s.branch
                );
            }
            std::process::exit(1);
        }
        Err(RemoveSessionError::Cancelled) => {
            println!("Aborted.");
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };

    // Kill tmux window if it exists
    if let Ok(Some(window)) = Window::find_by("@komrade_session", output.session.id.as_str()) {
        let _ = window.kill();
    }

    println!(
        "Removed session {} ({})",
        output.session.short_id(),
        output.session.dir_name().unwrap_or("-")
    );

    Ok(())
}
