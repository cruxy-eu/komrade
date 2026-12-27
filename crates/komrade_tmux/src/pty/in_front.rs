//! Whether the shell of a pane is what I type to, or a program that it runs.

use std::path::Path;
use std::process::Command;

/// Who gets what is typed in a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InFront {
    Shell,
    /// A program that the shell started and that it may wait for, as one that its configuration runs.
    Another,
}

/// Why it is not known who that is.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the programs in the terminal `{tty}` cannot be listed: {reason}")]
pub(super) struct InFrontError {
    tty: String,
    reason: String,
}

/// Who is in front in the terminal `tty`, whose shell is the process `shell`.
pub(super) fn in_front(tty: &Path, shell: u32) -> Result<InFront, InFrontError> {
    let failed = |reason: String| InFrontError {
        tty: tty.display().to_string(),
        reason,
    };
    let listed = Command::new("ps")
        .arg("-t")
        .arg(tty.strip_prefix("/dev").unwrap_or(tty))
        .args(["-o", "pid=,ppid=,pgid=,tpgid="])
        .output()
        .map_err(|error| failed(error.to_string()))?;
    let processes = String::from_utf8_lossy(&listed.stdout);
    among(&processes, shell).ok_or_else(|| failed(format!("the shell {shell} is not in it")))
}

/// Who is in front among `processes`: lines of a process, its parent, its group and the group in front.
///
/// zsh gives a program of its configuration a group of its own. bash and fish leave it in theirs, so a child of the shell
/// in the group of the shell is in front too. None when `shell` is not among them.
fn among(processes: &str, shell: u32) -> Option<InFront> {
    // A group may be -1, when there is none.
    let read = |line: &str| -> Option<[i64; 4]> {
        let numbers: Result<Vec<i64>, _> = line.split_whitespace().map(str::parse).collect();
        numbers.ok()?.try_into().ok()
    };
    let shell = i64::from(shell);
    let processes: Vec<[i64; 4]> = processes.lines().filter_map(read).collect();
    let &[_, _, group, front] = processes.iter().find(|[pid, ..]| *pid == shell)?;
    let runs_one = processes
        .iter()
        .any(|[_, parent, of, _]| *parent == shell && *of == group);
    Some(match group == front && !runs_one {
        true => InFront::Shell,
        false => InFront::Another,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_is_in_front_while_it_runs_nothing_there() {
        let alone = "  40     1    40    40\n";
        assert_eq!(among(alone, 40), Some(InFront::Shell));
        let with_a_job = "40 1 40 40\n41 40 41 40\n";
        assert_eq!(among(with_a_job, 40), Some(InFront::Shell));
        let with_a_daemon_of_its_group = "40 1 40 40\n41 1 40 40\n";
        assert_eq!(among(with_a_daemon_of_its_group, 40), Some(InFront::Shell));
    }

    #[test]
    fn a_program_that_the_shell_waits_for_is_in_front() {
        let in_its_own_group = "40 1 40 41\n41 40 41 41\n";
        assert_eq!(among(in_its_own_group, 40), Some(InFront::Another));
        let in_the_group_of_the_shell = "40 1 40 40\n41 40 40 40\n";
        assert_eq!(among(in_the_group_of_the_shell, 40), Some(InFront::Another));
    }

    #[test]
    fn a_shell_that_is_gone_is_not_known() {
        assert_eq!(among("", 40), None);
        assert_eq!(among("41 1 41 41\n", 40), None);
        assert!(in_front(Path::new("/dev/no-such-tty"), 40).is_err());
    }
}
