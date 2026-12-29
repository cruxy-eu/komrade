//! User prompt helpers for CLI interactions.

use std::io::{self, IsTerminal, Write};

use komrade_machine::prelude::*;

use crate::error::CmdError;

/// Asks a question, and says whether the answer was yes.
pub type Agree<'a> = &'a dyn Fn(&str) -> bool;

/// How to ask in the terminal that the command runs in, or none when it runs in no terminal.
pub fn in_terminal() -> Option<Agree<'static>> {
    io::stdin().is_terminal().then_some(&confirm)
}

/// Whether I agree that `words` mean `meant`, which they only match loosely, and to what `question` asks about it.
/// It is refused where nobody can be asked.
pub fn agrees_to_guess(
    agree: Option<Agree<'_>>,
    words: &str,
    meant: &str,
    question: &str,
) -> Result<bool, CmdError> {
    let Some(agree) = agree else {
        bail!(CmdError::failed(format!(
            "`{words}` means `{meant}`: name it so, as there is no terminal to ask in."
        )));
    };
    let agreed = agree(&format!("`{words}` is `{meant}`{question}"));
    if !agreed {
        println!("Aborted.");
    }
    Ok(agreed)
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
