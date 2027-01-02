//! What tmux starts in a pane whose shell runs a line first: no IO, and nothing that waits for the shell to read.

use std::path::Path;

use crate::client::DefaultShell;

/// The pane goes on when a line ends and when I stop it with `C-c`, so `sh` does not end with either. It becomes the shell
/// that tmux would have started, and leaves nothing of itself.
const OUTLIVES_THE_LINE: &str = "trap : INT QUIT";

/// How a shell is told what to do before a line and after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialect {
    Fish,
    Bash,
    Zsh,
    /// What the others of its family take too.
    Posix,
}

impl Dialect {
    /// That of the shell at `program`, when it is one that is known.
    fn of(program: &str) -> Option<Self> {
        match Path::new(program).file_name()?.to_str()? {
            "fish" => Some(Self::Fish),
            "bash" => Some(Self::Bash),
            "zsh" => Some(Self::Zsh),
            "sh" | "dash" | "ksh" | "ksh93" | "mksh" => Some(Self::Posix),
            _ => None,
        }
    }

    /// What runs before each prompt: `direnv` and the like set the environment of a directory there, and a shell that is
    /// handed its line shows no prompt.
    fn before(self) -> &'static str {
        match self {
            // For a line that it is handed, fish gives a program no group of its own, so nothing could bring one back.
            Self::Fish => "status job-control full\nemit fish_prompt",
            Self::Bash => {
                r#"for __komrade in "${PROMPT_COMMAND[@]}"; do eval "$__komrade"; done; unset __komrade"#
            }
            // zsh ends with the line, and would take the jobs with it that the line leaves in the background.
            Self::Zsh => {
                "setopt nohup; for __komrade in precmd $precmd_functions; do typeset -f $__komrade >/dev/null && $__komrade; done; unset __komrade"
            }
            Self::Posix => "",
        }
    }

    /// What brings a program back that `C-z` stopped: this shell ends with its line, and the next one does not know the
    /// program, so nothing would. bash leaves a loop when a program stops, so this is none there.
    ///
    /// A job in the background is left alone, and when `fg` fails this is over, or my shell would never follow.
    ///
    /// It is there after each line: bash becomes the last program that it is told to run, and would not take the terminal
    /// back from that, so that the next shell could not read it.
    fn after(self) -> &'static str {
        match self {
            // Its `jobs` says what is stopped in the language of the user alone.
            Self::Fish => {
                "function __komrade
  for job in (jobs -p)
    string match -q 'T*' -- (ps -o stat= -p $job); or continue
    fg $job; or test $status -gt 128; or return
    __komrade
    return
  end
end
__komrade >/dev/null 2>&1"
            }
            Self::Bash | Self::Zsh => {
                r#"__komrade() { [ -n "$(jobs -s)" ] || return 0; fg; case $? in 0 | 1[3-9]? | 2??) __komrade ;; esac; }
__komrade >/dev/null 2>&1"#
            }
            Self::Posix => {
                r#"__komrade() { case "$(jobs)" in *Stopped* | *Suspended*) ;; *) return 0 ;; esac; fg; case $? in 0 | 1[3-9]? | 2??) __komrade ;; esac; }
__komrade >/dev/null 2>&1"#
            }
        }
    }
}

/// The program and its arguments that tmux starts in place of `default`, whose shell reads its configuration, runs `line`
/// and then makes place for a shell as `default` says, which reads what I type.
///
/// The line is an argument of its own, so that no other shell reads it.
pub(super) fn with_first_line(line: &str, default: &DefaultShell) -> [String; 5] {
    let shell = quoted(&default.shell);
    let then = match &default.command {
        None => format!("{shell} -l"),
        // As tmux runs it.
        Some(command) => format!("{shell} -c {}", quoted(command)),
    };
    let (runs, line) = match interactive(default) {
        Some((command, dialect)) => (
            format!("{command} -i -c"),
            format!("{}\n{line}\n{}", dialect.before(), dialect.after()),
        ),
        // It takes no more for sure than what tmux itself asks of it. tmux reads a `;` at the end as its own.
        None => (format!("{shell} -c"), format!("{line}\n")),
    };
    let script = format!("{OUTLIVES_THE_LINE}\n{runs} \"$1\"\nexec {then}");
    [
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        script,
        "sh".to_owned(),
        line,
    ]
}

/// The command that starts my shell, to which options can be added, and how that shell is spoken to. A `default-command`
/// that is more than a shell is not taken apart: `default-shell` stands in for it then.
fn interactive(default: &DefaultShell) -> Option<(String, Dialect)> {
    let command = default.command.as_deref().and_then(|command| {
        let command = command.trim();
        let command = command.strip_prefix("exec ").unwrap_or(command).trim();
        let mut words = command.split_whitespace();
        let program = words.next()?;
        let is_plain = |c: char| c.is_alphanumeric() || "/._+-".contains(c);
        let is_an_option = |word: &str| {
            matches!(
                word,
                "-l" | "-i" | "-il" | "-li" | "--login" | "--interactive"
            )
        };
        let is_a_shell = program.chars().all(is_plain) && words.all(is_an_option);
        let dialect = Dialect::of(program)?;
        is_a_shell.then(|| (command.to_owned(), dialect))
    });
    command.or_else(|| {
        let dialect = Dialect::of(&default.shell)?;
        Some((format!("{} -l", quoted(&default.shell)), dialect))
    })
}

/// `text` as one word of `sh`.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default(shell: &str, command: Option<&str>) -> DefaultShell {
        DefaultShell {
            shell: shell.to_owned(),
            command: command.map(str::to_owned),
        }
    }

    /// The last two lines of what `sh` runs: the shell with the line, and the one that follows.
    fn script(shell: &str, command: Option<&str>) -> [String; 2] {
        let [_, _, script, ..] = with_first_line("just dev", &default(shell, command));
        let lines: Vec<&str> = script.lines().collect();
        let [trap, runs, then] = lines[..] else {
            panic!("{script}")
        };
        assert_eq!(trap, OUTLIVES_THE_LINE);
        [runs.to_owned(), then.to_owned()]
    }

    #[test]
    fn the_line_runs_in_the_shell_that_tmux_starts_and_that_shell_follows() {
        for (shell, command, runs, then) in [
            ("/bin/zsh", None, "'/bin/zsh' -l -i", "'/bin/zsh' -l"),
            (
                "/usr/bin/fish",
                Some("/usr/bin/fish"),
                "/usr/bin/fish -i",
                "'/usr/bin/fish' -c '/usr/bin/fish'",
            ),
            (
                "/bin/sh",
                Some("exec bash --login"),
                "bash --login -i",
                "'/bin/sh' -c 'exec bash --login'",
            ),
            (
                "/it's/bash",
                None,
                r"'/it'\''s/bash' -l -i",
                r"'/it'\''s/bash' -l",
            ),
        ] {
            let expected = [format!("{runs} -c \"$1\""), format!("exec {then}")];
            assert_eq!(script(shell, command), expected);
        }
    }

    #[test]
    fn a_default_command_that_is_more_than_a_shell_follows_and_does_not_get_the_line() {
        for command in [
            "htop",
            "bash -c fish",
            "$SHELL -l",
            "reattach-to-user-namespace -l zsh",
            "echo hi; fish",
        ] {
            let [runs, then] = script("/bin/bash", Some(command));
            assert_eq!(runs, "'/bin/bash' -l -i -c \"$1\"");
            assert_eq!(then, format!("exec '/bin/bash' -c '{command}'"));
        }
    }

    #[test]
    fn the_line_is_handed_over_as_it_is_and_a_shell_that_is_not_known_gets_it_alone() {
        let line = "echo 'it''s' \"$HOME\" # done;";
        let [.., known] = with_first_line(line, &default("/bin/zsh", None));
        assert!(known.contains(&format!("\n{line}\n")), "{known}");

        let [_, _, script, _, unknown] = with_first_line(line, &default("/opt/nu", None));
        assert!(script.contains("'/opt/nu' -c \"$1\""), "{script}");
        assert_eq!(unknown, format!("{line}\n"));
    }
}
