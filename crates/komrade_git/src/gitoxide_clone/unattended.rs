//! What a fetch needs when nobody sits in front of it: what it starts asks nothing, and gives up on a connection that is
//! dead. Review fetches without being asked, so a question would wait for an answer that nobody knows is wanted.

use std::cell::Cell;
use std::ffi::{OsStr, OsString};
use std::io;
use std::process::{Command, Stdio};

use gix::credentials::helper::{Action, NextAction};
use gix::credentials::protocol::{Context, Outcome};
use gix::error::ErrorExt;
use gix::protocol::transport::client::blocking_io::ssh::ProgramKind;
use gix::protocol::transport::client::blocking_io::ssh::connect::Options;
use gix::url::Scheme;

/// What OpenSSH is told: it asks for no password, no passphrase and no host, and ends when the other side is silent for a
/// minute, as after the machine slept. What the user's own command says comes before it, and counts.
const UNATTENDED_SSH: &str =
    "-o BatchMode=yes -o ConnectTimeout=20 -o ServerAliveInterval=15 -o ServerAliveCountMax=4";

/// The ssh of `options`, told to ask nothing and to end. A program that is no OpenSSH knows none of its options, and stays
/// as it is.
pub(super) fn ssh(options: Options) -> Options {
    let command = options.ssh_command().to_owned();
    let is_openssh = match options.kind {
        Some(kind) => kind == ProgramKind::Ssh,
        None => ProgramKind::from(program_of(&command, options.disallow_shell)) == ProgramKind::Ssh,
    };
    if !is_openssh {
        return options;
    }
    // A command that no shell may read is the path of a program. It is quoted, so that the options are no part of it.
    let mut told = match options.disallow_shell {
        true => quoted(&command),
        false => command,
    };
    told.push(" ");
    told.push(UNATTENDED_SSH);
    Options {
        command: Some(told),
        disallow_shell: false,
        kind: Some(ProgramKind::Ssh),
    }
}

/// The program that `command` starts: the whole of it when no shell reads it, and its first word otherwise.
fn program_of(command: &OsStr, disallow_shell: bool) -> &OsStr {
    let first = command.to_str().and_then(|it| it.split_whitespace().next());
    match first {
        Some(first) if !disallow_shell => OsStr::new(first),
        _ => command,
    }
}

/// `program` as one word of a shell.
fn quoted(program: &OsStr) -> OsString {
    let program = program.to_string_lossy().replace('\'', r"'\''");
    OsString::from(format!("'{program}'"))
}

/// Why git gave no credentials.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
enum CredentialsError {
    #[error("git knows no credentials, and nobody is asked for them")]
    NoneKnown,
    #[error("whether git knows credentials is not known: {reason}")]
    NotAnswered { reason: String },
}

fn not_answered(error: impl ToString) -> CredentialsError {
    CredentialsError::NotAnswered {
        reason: error.to_string(),
    }
}

/// The name that a token is the password of: forges take a token under it, whoever the token belongs to.
const TOKEN_USERNAME: &str = "x-access-token";

/// The login of one fetch, which gitoxide asks for only when the address wants one.
pub(super) struct Login {
    token: Option<String>,
    /// Over ssh, gitoxide knows only from what the program wrote that nobody was let in, and that is not certain.
    is_certain: bool,
    is_missing: Cell<bool>,
}

impl Login {
    /// With `token`, or without one with the credentials of the user, for an address of `scheme`.
    pub(super) fn new(token: Option<String>, scheme: &Scheme) -> Self {
        Self {
            token,
            is_certain: matches!(scheme, Scheme::Http | Scheme::Https),
            is_missing: Cell::new(false),
        }
    }

    /// Whether the address wanted a login, and there was none or it did not take it.
    pub(super) fn is_missing(&self) -> bool {
        self.is_missing.get()
    }

    /// Does `action` for gitoxide, which has a login forgotten only when the address did not take it.
    pub(super) fn answer(&self, action: Action) -> gix::Result<Option<Outcome>> {
        if matches!(action, Action::Erase(_)) {
            self.is_missing.set(self.is_certain);
        }
        match (&self.token, action) {
            (Some(token), Action::Get(context)) => Ok(Some(Outcome {
                identity: gix::sec::identity::Account {
                    username: TOKEN_USERNAME.to_owned(),
                    password: token.clone(),
                    oauth_refresh_token: None,
                },
                next: context.into(),
            })),
            // Nothing is stored and nothing is forgotten: the token is komrade's own to hold.
            (Some(_), Action::Store(_) | Action::Erase(_)) => Ok(None),
            (None, action) => credentials(action).map_err(|error| {
                if error == CredentialsError::NoneKnown {
                    self.is_missing.set(self.is_certain);
                }
                error.raise()
            }),
        }
    }
}

/// Has git do `action` with the credentials of the user, as its configuration says, and without a question to the user.
fn credentials(action: Action) -> Result<Option<Outcome>, CredentialsError> {
    ask(git_credential(&action), action)
}

/// `git credential` for `action`, which asks in no terminal and through no askpass program. A helper of the configuration is
/// told so too.
fn git_credential(action: &Action) -> Command {
    let mut command = Command::new(gix::path::env::exe_invocation());
    command
        .args(["-c", "credential.interactive=false", "credential"])
        .arg(action.as_arg(false))
        .env("GIT_TERMINAL_PROMPT", "0")
        // An empty one also takes the place of `core.askPass` and of `SSH_ASKPASS`.
        .env("GIT_ASKPASS", "")
        .env("GCM_INTERACTIVE", "never");
    command
}

fn ask(mut command: Command, action: Action) -> Result<Option<Outcome>, CredentialsError> {
    let answers = match action.expects_output() {
        true => Stdio::piped(),
        false => Stdio::null(),
    };
    let mut git = command
        .stdin(Stdio::piped())
        .stdout(answers)
        .spawn()
        .map_err(not_answered)?;
    if let Some(mut stdin) = git.stdin.take() {
        match action.send(&mut stdin) {
            // It ended before it read everything, and its exit code says how.
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {}
            sent => sent.map_err(not_answered)?,
        }
    }
    let output = git.wait_with_output().map_err(not_answered)?;
    let Action::Get(asked) = action else {
        return Ok(None);
    };
    if !output.status.success() {
        return Err(CredentialsError::NoneKnown);
    }
    let answer = Context::from_bytes(&output.stdout, asked.options).map_err(not_answered)?;
    let (Some(username), Some(password)) = (answer.username.clone(), answer.password.clone())
    else {
        return Err(CredentialsError::NoneKnown);
    };
    Ok(Some(Outcome {
        identity: gix::sec::identity::Account {
            username,
            password,
            oauth_refresh_token: answer.oauth_refresh_token.clone(),
        },
        next: NextAction::from(answer),
    }))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    fn told(command: Option<&str>, disallow_shell: bool, kind: Option<ProgramKind>) -> String {
        let options = Options {
            command: command.map(OsString::from),
            disallow_shell,
            kind,
        };
        let told = ssh(options);
        assert!(!(told.disallow_shell && told.kind == Some(ProgramKind::Ssh)));
        told.ssh_command().to_string_lossy().into_owned()
    }

    #[test]
    fn openssh_is_told_to_ask_nothing_and_to_end_after_what_the_user_says_to_it() {
        let ssh = Some(ProgramKind::Ssh);
        for (command, disallow_shell, kind, starts_with) in [
            (None, false, None, "ssh "),
            (
                Some("ssh -i ~/.ssh/work"),
                false,
                None,
                "ssh -i ~/.ssh/work ",
            ),
            (Some("/usr/bin/ssh"), false, None, "/usr/bin/ssh "),
            (Some("my-wrapper --fast"), false, ssh, "my-wrapper --fast "),
            (Some("/it's mine/ssh"), true, None, r"'/it'\''s mine/ssh' "),
        ] {
            let told = told(command, disallow_shell, kind);
            assert_eq!(told, format!("{starts_with}{UNATTENDED_SSH}"));
        }
    }

    #[test]
    fn a_program_that_is_no_openssh_is_started_as_the_user_says() {
        let plink = Some(ProgramKind::Plink);
        for (command, disallow_shell, kind) in [
            ("plink -batch", false, None),
            ("my-wrapper", false, None),
            ("/my programs/wrapper", true, None),
            ("ssh", false, plink),
        ] {
            assert_eq!(told(Some(command), disallow_shell, kind), command);
        }
    }

    /// What `git credential` answers about an address on a machine whose git is configured as `configuration` says.
    fn asked(directory: &Path, configuration: &str) -> Result<Option<Outcome>, CredentialsError> {
        let file = directory.join("gitconfig");
        fs::write(&file, configuration).expect("the configuration is written");
        let action = Action::get_for_url("https://example.com/acme/widgets.git");
        let mut command = git_credential(&action);
        command
            .env("GIT_CONFIG_GLOBAL", file)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("SSH_ASKPASS", askpass(directory));
        ask(command, action)
    }

    /// A program that leaves a file behind when it is asked for a password.
    fn askpass(directory: &Path) -> std::path::PathBuf {
        let (program, asked) = (directory.join("askpass"), directory.join("asked"));
        let script = format!("#!/bin/sh\ntouch '{}'\necho secret\n", asked.display());
        crate::test_program::write_program(&program, &script);
        program
    }

    #[test]
    fn a_login_is_missing_once_it_was_not_taken_and_over_ssh_that_is_not_certain() {
        let address = "https://example.com/acme/widgets.git";
        for (scheme, is_missing) in [(Scheme::Https, true), (Scheme::Ssh, false)] {
            let login = Login::new(Some("a-secret".to_owned()), &scheme);
            let answer = login.answer(Action::get_for_url(address));
            let given = answer.expect("answered").expect("a login");
            assert_eq!(given.identity.password, "a-secret");
            login.answer(given.next.clone().store()).expect("taken");
            assert!(!login.is_missing(), "{scheme:?}");

            login.answer(given.next.erase()).expect("not taken");
            assert_eq!(login.is_missing(), is_missing, "{scheme:?}");
        }
    }

    #[test]
    fn credentials_that_git_does_not_have_are_asked_of_nobody() {
        let directory = tempfile::tempdir().expect("a directory");
        let program = askpass(directory.path());
        let configuration = format!("[core]\naskPass = {}\n", program.display());

        let answer = asked(directory.path(), &configuration);

        assert_eq!(answer.err(), Some(CredentialsError::NoneKnown));
        assert!(
            !directory.path().join("asked").exists(),
            "a password was asked for"
        );
    }

    #[test]
    fn credentials_that_a_helper_of_the_user_has_are_used() {
        let directory = tempfile::tempdir().expect("a directory");
        let helper = "!f() { echo username=ada; echo password=secret; }; f";
        let configuration = format!("[credential]\nhelper = \"{helper}\"\n");

        let answer = asked(directory.path(), &configuration);

        let outcome = answer.expect("answered").expect("credentials");
        assert_eq!(outcome.identity.username, "ada");
        assert_eq!(outcome.identity.password, "secret");
    }
}
