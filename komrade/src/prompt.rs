//! User prompt helpers for CLI interactions.

use std::io::{self, Write};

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
