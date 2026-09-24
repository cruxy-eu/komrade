//! Shell commands built from words, quoted once when rendered.

use std::fmt;

/// A command line for a POSIX shell: a program and its arguments, each
/// rendered as one shell word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellCommand {
    words: Vec<String>,
}

impl ShellCommand {
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            words: vec![program.into()],
        }
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.words.push(arg.into());
        self
    }

    /// Append `flag` and `value` if there is a value.
    pub fn opt(self, flag: &str, value: Option<impl Into<String>>) -> Self {
        match value {
            Some(value) => self.arg(flag).arg(value),
            None => self,
        }
    }
}

impl fmt::Display for ShellCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let words: Vec<String> = self.words.iter().map(|w| quote(w)).collect();
        f.write_str(&words.join(" "))
    }
}

/// `s` as a single shell word, quoted only when it has to be.
pub fn quote(s: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./=:,@%+".contains(c);
    if !s.is_empty() && s.chars().all(plain) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_stay_bare() {
        assert_eq!(quote("--model"), "--model");
        assert_eq!(quote("Read,Edit"), "Read,Edit");
    }

    #[test]
    fn other_words_are_single_quoted() {
        assert_eq!(quote("fix it"), "'fix it'");
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote(""), "''");
    }

    #[test]
    fn renders_quoted_words() {
        let command = ShellCommand::new("claude")
            .opt("--model", Some("opus"))
            .opt("--effort", None::<String>)
            .arg("fix it");
        assert_eq!(command.to_string(), "claude --model opus 'fix it'");
    }
}
