//! User prompt helpers for CLI interactions.

use std::io::{self, IsTerminal, Write};

/// Asks a question, and says whether the answer was yes.
pub type Agree<'a> = &'a dyn Fn(&str) -> bool;

/// How to ask in the terminal that the command runs in, or none when it runs in no terminal.
pub fn in_terminal() -> Option<Agree<'static>> {
    io::stdin().is_terminal().then_some(&confirm)
}

/// Ask the user for confirmation.
/// Returns true if the user confirms, false otherwise.
pub fn confirm(message: &str) -> bool {
    println!("{}", message);
    print!("[y/N]: ");
    io::stdout().flush().unwrap();

    let mut input = String::new();
    io::stdin().read_line(&mut input).unwrap();
    input.trim().eq_ignore_ascii_case("y")
}
