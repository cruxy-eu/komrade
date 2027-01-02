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
    Helper,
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
        // Its name goes on with the system that it is for, as `gitstatusd-linux-x86_64`.
        if HELPERS.iter().any(|helper| program.starts_with(helper)) {
            return Self::Helper;
        }
        if makes_completions_of_fish(program, words.clone()) {
            return Self::Helper;
        }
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

/// What a shell has beside it for its own prompt. Nothing is lost with one of them.
const HELPERS: [&str; 1] = ["gitstatusd"];

/// Whether this is fish reading the manuals for its completions, which it does by itself at its first start, in the
/// background and with no parent. It takes seconds or minutes, and fish makes them again when I ask.
///
/// A script of mine is run by the same programs, so it goes by what it is told: every version since 4.0 says both.
fn makes_completions_of_fish<'a>(
    program: &str,
    mut words: impl Iterator<Item = &'a str> + Clone,
) -> bool {
    let runs_it = program == "sh" || program.to_ascii_lowercase().starts_with("python");
    runs_it
        && words.clone().any(|word| word == "--manpath")
        && words.any(|word| word.ends_with("/fish/generated_completions"))
}

/// What runs among `processes`: lines of a process, its parent and its command line. None when `first` is not among them.
///
/// Each one that is not known to be nothing counts, whoever its parent is: a job in the background stays in the terminal
/// when the shell that started it is gone. It may end with the session, as under fish, or go on where nobody sees it, as
/// under bash.
fn next_to(processes: &str, first: u32) -> Option<Running> {
    let read = |line: &str| -> Option<(u32, u32, Process)> {
        let (pid, rest) = line.trim().split_once(char::is_whitespace)?;
        let (parent, command_line) = rest.trim().split_once(char::is_whitespace)?;
        let process = Process::of(command_line);
        Some((pid.parse().ok()?, parent.parse().ok()?, process))
    };
    let lines = processes.lines().filter(|it| !it.trim().is_empty());
    let processes: Vec<(u32, u32, Process)> = lines.map(read).collect::<Option<_>>()?;
    let (_, _, process) = processes.iter().find(|(pid, ..)| *pid == first)?;
    let others = |than: u32| {
        processes
            .iter()
            .filter(move |(pid, _, process)| match process {
                Process::Helper => false,
                Process::Prompt | Process::Told | Process::Program => *pid != than,
            })
    };
    let waits = match process {
        Process::Prompt => others(first).next().is_none(),
        // tmux has one shell run its `default-command`, and fish stays there until the shell that it started ends.
        Process::Told => {
            let others: Vec<_> = others(first).collect();
            matches!(others[..], [(_, parent, Process::Prompt)] if *parent == first)
        }
        Process::Helper | Process::Program => false,
    };
    Some(match waits {
        true => Running::Nothing,
        false => Running::AProgram,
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
            (
                "40 1 zsh\n41 40 gitstatusd-linux-x86_64 -G v1\n",
                Running::Nothing,
            ),
            ("40 1 zsh\n41 1 npm run dev\n", Running::AProgram),
            ("40 1 zsh\n41 1 bash\n", Running::AProgram),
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
                "40 1 fish -c /bin/fish\n41 40 /bin/fish\n42 1 make\n",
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
    fn fish_that_makes_its_completions_runs_nothing_of_mine() {
        let made = "/home/me/.cache/fish/generated_completions";
        let options = format!("--manpath --cleanup-in {made}");
        // As fish 4.0, 4.2 and the ones after it say it, and as `ps` of macOS says a line break.
        for command_line in [
            format!("python3 -B /usr/share/fish/tools/create_manpage_completions.py {options}"),
            format!("/bin/sh -c \\012 c=$(cat)\\012 -- python3 -B - {options}"),
            format!("/opt/Python.app/Contents/MacOS/Python -B - --manpath --directory={made}"),
        ] {
            let processes = format!("40 1 -fish\n41 1 {command_line}\n");
            let expected = Some(Running::Nothing);
            assert_eq!(next_to(&processes, 40), expected, "{processes}");
        }
        for command_line in [
            "python3 -B - --manpath".to_owned(),
            format!("python3 clean.py {made}"),
            format!("rsync {options}"),
            "/bin/sh -c make".to_owned(),
        ] {
            let processes = format!("40 1 -fish\n41 1 {command_line}\n");
            let expected = Some(Running::AProgram);
            assert_eq!(next_to(&processes, 40), expected, "{processes}");
        }
    }

    #[test]
    fn a_terminal_that_is_not_there_is_not_known() {
        assert!(running(Path::new("/dev/no-such-tty"), 40).is_err());
    }
}
