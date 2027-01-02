//! Whether more runs in a pane than a shell that waits.

use std::path::Path;
use std::process::Command;

use komrade_pty::{Running, listed_by};

use crate::client::ANSWERS_WITHIN;

/// Why it is not known.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the programs in the terminal `{tty}` cannot be listed: {reason}")]
pub(super) struct NotListed {
    tty: String,
    reason: String,
}

/// What runs in the terminal `tty`, where tmux started the process `first`.
pub(super) fn running(tty: &Path, first: u32) -> Result<Running, NotListed> {
    let mut ps = Command::new("ps");
    ps.arg("-ww")
        .arg("-t")
        .arg(tty.strip_prefix("/dev").unwrap_or(tty))
        .args(["-o", "pid=,ppid=,args="]);
    listed_by(ps, ANSWERS_WITHIN)
        .map_err(|error| error.to_string())
        .and_then(|processes| {
            next_to(&processes, first).ok_or_else(|| format!("the process {first} is not in it"))
        })
        .map_err(|reason| NotListed {
            tty: tty.display().to_string(),
            reason,
        })
}

/// What a process is, as its command line says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Process {
    /// A shell that reads what I type: it has nothing but options.
    Prompt,
    /// A shell that was told what to run.
    Told,
    Program,
}

const SHELLS: [&str; 12] = [
    "ash", "bash", "csh", "dash", "elvish", "fish", "ksh", "mksh", "nu", "sh", "tcsh", "zsh",
];

impl Process {
    fn of(command_line: &str) -> Self {
        let mut words = command_line.split_whitespace();
        // A login shell has a `-` in front, and any may have its whole path.
        let program = words.next().unwrap_or_default().trim_start_matches('-');
        let program = program.rsplit('/').next().unwrap_or(program);
        if !SHELLS.contains(&program) {
            return Self::Program;
        }
        for word in words {
            if !word.starts_with('-') {
                return Self::Program;
            }
            if !word.starts_with("--") && word.contains('c') {
                return Self::Told;
            }
        }
        Self::Prompt
    }
}

/// What runs among `processes`: lines of a process, its parent and its command line. None when `first` is not among them.
///
/// A job that is stopped or in the background counts: it ends with the session too, and nothing shows it.
fn next_to(processes: &str, first: u32) -> Option<Running> {
    let read = |line: &str| -> Option<(u32, u32, Process)> {
        let (pid, rest) = line.trim().split_once(char::is_whitespace)?;
        let (parent, command_line) = rest.trim().split_once(char::is_whitespace)?;
        let process = Process::of(command_line);
        Some((pid.parse().ok()?, parent.parse().ok()?, process))
    };
    let processes: Vec<(u32, u32, Process)> = processes.lines().filter_map(read).collect();
    let children = |of: u32| -> Vec<(u32, Process)> {
        let children = processes.iter().filter(|(_, parent, _)| *parent == of);
        children.map(|(pid, _, process)| (*pid, *process)).collect()
    };
    let (_, _, process) = processes.iter().find(|(pid, ..)| *pid == first)?;
    let waiting = match process {
        Process::Prompt => Some(first),
        // tmux has one shell run its `default-command`, and fish stays there until the shell that it started ends.
        Process::Told => match children(first)[..] {
            [(pid, Process::Prompt)] => Some(pid),
            _ => None,
        },
        Process::Program => None,
    };
    Some(match waiting {
        Some(shell) if children(shell).is_empty() => Running::Nothing,
        Some(_) | None => Running::AProgram,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_shell_that_reads_what_i_type_and_has_no_child_runs_nothing() {
        for (processes, expected) in [
            ("  40     1 zsh\n", Running::Nothing),
            ("40 1 -fish\n", Running::Nothing),
            ("40 1 /bin/zsh -l\n41 1 gitstatusd\n", Running::Nothing),
            ("40 1 bash\n41 40 vim notes\n", Running::AProgram),
            ("40 1 bash\n41 40 bash\n", Running::AProgram),
            ("40 1 bash deploy.sh\n", Running::AProgram),
            ("40 1 vim\n", Running::AProgram),
        ] {
            assert_eq!(next_to(processes, 40), Some(expected), "{processes}");
        }
        assert_eq!(next_to("41 1 zsh\n", 40), None, "it is gone");
    }

    #[test]
    fn a_shell_that_tmux_has_another_one_start_waits_too_and_one_with_a_line_does_not() {
        for (processes, expected) in [
            (
                "40 1 fish -c /bin/fish\n41 40 /bin/fish\n",
                Running::Nothing,
            ),
            (
                "40 1 fish -c /bin/fish\n41 40 /bin/fish\n42 41 vim\n",
                Running::AProgram,
            ),
            (
                "40 1 /bin/sh -c trap\n41 40 /bin/zsh -l -i -c claude\n",
                Running::AProgram,
            ),
            ("40 1 sh -c make\n41 40 make\n", Running::AProgram),
            ("40 1 sh -c read\n", Running::AProgram),
        ] {
            assert_eq!(next_to(processes, 40), Some(expected), "{processes}");
        }
    }

    #[test]
    fn a_terminal_that_is_not_there_is_not_known() {
        assert!(running(Path::new("/dev/no-such-tty"), 40).is_err());
    }
}
