//! The question that `komrade stop` and `komrade workspace rm` ask in a tmux popup, which needs no terminal of their
//! own: `! komrade stop` in an agent has none.

use std::io::{BufRead, Write};
use std::process::ExitCode;

use clap::Args;
use komrade_pty::PtyName;
use komrade_tmux::{PopupAnswer, TmuxContext, TmuxError, TmuxPtyBackend};

use crate::cmd::end_workspace::bullets;
use crate::cmd::tmux::{quoted, quoted_text, server};

/// What becomes of all that, once it is ended. The branch of a worktree stays in its clone.
pub const WHAT_GOES: &str = "What is not committed is lost, and so is every repository inside.\n\
     The commits of its branch stay on it: on no remote, in this clone alone.";

/// Why there is no answer to a question that somebody could have seen.
pub const NOT_ANSWERED: &str =
    "the question in the tmux popup got no answer: another popup may be open";

/// Arguments for the question in the popup.
#[derive(Args)]
pub struct StopAskArgs {
    /// What would end, as "the workspace `kp/authz`"
    pub what: String,

    /// One thing that would be lost
    #[arg(long = "holds")]
    pub holds: Vec<String>,
}

/// Asks in a popup over the tmux session `over` whether `what` may end, though what it `holds` is lost with it.
pub fn ask_in_popup(
    over: &PtyName,
    what: &str,
    holds: &[String],
) -> std::result::Result<PopupAnswer, TmuxError> {
    let komrade = std::env::current_exe()?;
    let mut command = format!("{} stop-ask", quoted(&komrade));
    for line in holds {
        command.push_str(&format!(" --holds={}", quoted_text(line)));
    }
    command.push_str(&format!(" -- {}", quoted_text(what)));
    server().ask_in_popup(over, " ☭ KOMRADE ", &command, height(holds))
}

/// How many lines the question takes with its frame. tmux makes a popup that is higher than its client smaller.
fn height(holds: &[String]) -> u16 {
    let width = usize::from(TmuxPtyBackend::<TmuxContext>::POPUP_WIDTH) - 2;
    let lines = holds
        .iter()
        .map(|line| (line.chars().count() + 4).div_ceil(width));
    u16::try_from(lines.sum::<usize>() + 11).unwrap_or(u16::MAX)
}

/// The question in the popup, which is answered with the exit code: yes only on a `y`.
pub fn stop_ask(args: StopAskArgs) -> ExitCode {
    println!();
    println!(" Komrade, {} still holds", args.what);
    println!("{}", bullets(&args.holds));
    for line in WHAT_GOES.lines() {
        println!(" {line}");
    }
    println!();
    print!(" Press y and Enter to end it anyway. Anything else spares it: ");
    let _ = std::io::stdout().flush();

    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    if answer.trim().eq_ignore_ascii_case("y") {
        ExitCode::from(PopupAnswer::YES)
    } else {
        ExitCode::from(PopupAnswer::NO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_popup_is_as_high_as_what_it_lists() {
        assert_eq!(height(&["uncommitted changes".into()]), 12);
        assert_eq!(height(&["x".repeat(71), "y".into()]), 14);
    }
}
