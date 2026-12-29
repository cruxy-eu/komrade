//! Words for a shell: komrade writes command lines that one of tmux, of a new session or of mine reads.

use std::path::Path;

/// `path` as one word of a shell: the one that tmux runs a command in, or mine.
pub fn quoted(path: &Path) -> String {
    quoted_text(&path.to_string_lossy())
}

/// `text` as one word of a POSIX shell, and of fish, which reads a backslash between quotes too: so each is outside them.
pub fn quoted_text(text: &str) -> String {
    let mut word = String::from("'");
    for c in text.chars() {
        match c {
            '\'' => word.push_str(r"'\''"),
            '\\' => word.push_str(r"'\\'"),
            c => word.push(c),
        }
    }
    word.push('\'');
    word
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn a_path_is_one_word_of_the_shell_whatever_it_holds() {
        assert_eq!(
            quoted(Path::new("/Users/me/.cargo/bin/komrade")),
            "'/Users/me/.cargo/bin/komrade'"
        );
        assert_eq!(
            quoted(Path::new("/opt/it's here/komrade")),
            r"'/opt/it'\''s here/komrade'"
        );
        assert_eq!(quoted(Path::new(r"/a\")), r"'/a'\\''");
    }

    /// A shell that is not on this machine is left out, which is said past what the test harness captures. CI has them
    /// all.
    #[test]
    fn every_shell_reads_the_same_word() {
        let path = r"/it's a/$HOME \\ `x` !! *;#/komrade\";
        let line = format!("printf %s {}", quoted(Path::new(path)));
        // None reads the configuration of whoever runs this.
        let shells: [(&str, &[&str]); 4] = [
            ("sh", &[]),
            ("bash", &[]),
            ("zsh", &["-f"]),
            ("fish", &["--no-config"]),
        ];
        for (shell, plain) in shells {
            let said = std::process::Command::new(shell)
                .args(plain)
                .args(["-c", &line])
                .env_remove("BASH_ENV")
                .output();
            match said {
                Ok(said) => assert_eq!(String::from_utf8_lossy(&said.stdout), path, "{shell}"),
                Err(error) => {
                    let is_ci = std::env::var_os("CI").is_some();
                    assert!(shell != "sh" && !is_ci, "`{shell}`: {error}");
                    let _ = writeln!(std::io::stderr(), "not tried with `{shell}`: {error}");
                }
            }
        }
    }
}
