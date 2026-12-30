//! What a fetch needs when nobody sits in front of it: what it starts asks nothing, and gives up on a connection that is
//! dead. Review fetches without being asked, so a question would wait for an answer that nobody knows is wanted.

use std::ffi::{OsStr, OsString};
use std::io;
use std::process::{Command, Stdio};

use gix::credentials::helper::{Action, NextAction};
use gix::credentials::protocol::{Context, Outcome};
use gix::error::{ErrorExt, ResultExt, message};
use gix::protocol::transport::client::blocking_io::ssh::ProgramKind;
use gix::protocol::transport::client::blocking_io::ssh::connect::Options;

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

/// Has git do `action` with the credentials of the user, as its configuration says, and without a question to the user.
pub(super) fn credentials(action: Action) -> gix::Result<Option<Outcome>> {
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

fn ask(mut command: Command, action: Action) -> gix::Result<Option<Outcome>> {
    let not_run = || message("git credential could not be run");
    let answers = match action.expects_output() {
        true => Stdio::piped(),
        false => Stdio::null(),
    };
    let mut git = command
        .stdin(Stdio::piped())
        .stdout(answers)
        .spawn()
        .or_raise(not_run)?;
    if let Some(mut stdin) = git.stdin.take() {
        match action.send(&mut stdin) {
            // It ended before it read everything, and its exit code says how.
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {}
            sent => sent.or_raise(not_run)?,
        }
    }
    let output = git.wait_with_output().or_raise(not_run)?;
    let Action::Get(asked) = action else {
        return Ok(None);
    };
    let none_known = || message("git knows no credentials, and nobody is asked for them");
    if !output.status.success() {
        return Err(none_known().raise());
    }
    let answer = Context::from_bytes(&output.stdout, asked.options)?;
    let (Some(username), Some(password)) = (answer.username.clone(), answer.password.clone())
    else {
        return Err(none_known().raise());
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
    fn asked(directory: &Path, configuration: &str) -> gix::Result<Option<Outcome>> {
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
        use std::os::unix::fs::PermissionsExt;

        let (program, asked) = (directory.join("askpass"), directory.join("asked"));
        let script = format!("#!/bin/sh\ntouch '{}'\necho secret\n", asked.display());
        fs::write(&program, script).expect("the program is written");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("it can be run");
        program
    }

    #[test]
    fn credentials_that_git_does_not_have_are_asked_of_nobody() {
        let directory = tempfile::tempdir().expect("a directory");
        let program = askpass(directory.path());
        let configuration = format!("[core]\naskPass = {}\n", program.display());

        let answer = asked(directory.path(), &configuration);

        assert!(answer.is_err(), "{answer:?}");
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
