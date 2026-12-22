//! Making a clone: next to where it goes, and there only once it is whole.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use komrade_git::command::run_git_at;
use komrade_workspaces::MakeCloneError;
use tokio::process::Command;

/// Clones `url` to `path`, where nothing is.
pub(crate) async fn clone(url: &str, path: &Path) -> Result<(), MakeCloneError> {
    let failed = |reason: String| MakeCloneError::NotCloned {
        url: url.into(),
        reason: in_one_line(&reason),
    };
    let Some(partial) = partial(path) else {
        return Err(failed(format!("`{}` names no directory", path.display())));
    };
    // What a clone left that was broken off.
    remove(&partial)
        .await
        .map_err(|error| failed(error.to_string()))?;
    let (at, from) = (partial.clone(), url.to_owned());
    let ssh = tokio::task::spawn_blocking(move || silent_ssh(&at, &from))
        .await
        .map_err(|error| failed(error.to_string()))?
        .map_err(&failed)?;
    remove(&partial)
        .await
        .map_err(|error| failed(error.to_string()))?;

    let mut git = Command::new("git");
    git.args(["clone", "--quiet", "--", url])
        .arg(&partial)
        .stdin(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("GCM_INTERACTIVE", "never")
        .kill_on_drop(true);
    if let Some(ssh) = ssh {
        git.env("GIT_SSH_COMMAND", ssh);
    }
    let made = match git.output().await {
        Ok(output) if output.status.success() => move_to(&partial, path).await,
        Ok(output) => Err(refusal(url, &String::from_utf8_lossy(&output.stderr))),
        Err(error) => Err(failed(error.to_string())),
    };
    if made.is_err()
        && let Err(error) = remove(&partial).await
    {
        tracing::warn!(%error, path = %partial.display(), "what is left of a clone could not be removed");
    }
    made
}

/// Where the clone at `path` is while it is made: hidden, so that no search finds it.
fn partial(path: &Path) -> Option<PathBuf> {
    let mut name = OsString::from(".");
    name.push(path.file_name()?);
    name.push(".cloning");
    Some(path.with_file_name(name))
}

async fn remove(directory: &Path) -> std::io::Result<()> {
    match tokio::fs::remove_dir_all(directory).await {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Moves the clone at `partial` to `path`, unless something came there meanwhile: a move would replace a directory
/// that is empty.
async fn move_to(partial: &Path, path: &Path) -> Result<(), MakeCloneError> {
    let taken = || MakeCloneError::PathTaken { path: path.into() };
    if path.symlink_metadata().is_ok() {
        return Err(taken());
    }
    tokio::fs::rename(partial, path).await.map_err(|_| taken())
}

/// The command with which git reaches `url` over SSH and asks for nothing. None leaves git the one it takes itself.
///
/// The user may have set another command, with another key, for the repositories in some directory or from some host.
/// So it is read in a repository at `directory`, where the clone is made, which this makes.
fn silent_ssh(directory: &Path, url: &str) -> Result<Option<String>, String> {
    let set = |variable| std::env::var(variable).ok().filter(|text| !text.is_empty());
    if let Some(command) = set("GIT_SSH_COMMAND") {
        return Ok(without_questions(&command));
    }
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    for args in [
        &["init", "--quiet"][..],
        &["config", "remote.origin.url", url],
    ] {
        run_git_at(directory, args).map_err(|error| error.to_string())?;
    }
    // It fails when no command is set.
    let command = run_git_at(directory, &["config", "--get", "core.sshCommand"]).ok();
    Ok(match command {
        Some(command) => without_questions(&command),
        None if set("GIT_SSH").is_some() => None,
        None => without_questions("ssh"),
    })
}

/// `command` with the option that has `ssh` fail where it would ask. None when it starts another program, which need
/// not know that option.
fn without_questions(command: &str) -> Option<String> {
    let program = command.split_whitespace().next()?;
    (Path::new(program).file_name()? == "ssh").then(|| format!("{command} -o BatchMode=yes"))
}

/// What git `said`, in one line and with no user or password in a URL: the user's own configuration may have git
/// replace the URL it is handed with one that has them.
fn in_one_line(said: &str) -> String {
    let words = said.split_whitespace().map(|word| {
        let public = word.split_once("://").and_then(|(scheme, rest)| {
            let (_, host) = rest.rsplit_once('@')?;
            Some(format!("{scheme}://{host}"))
        });
        public.unwrap_or_else(|| word.to_owned())
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Why `url` was not cloned, from what git `said`.
fn refusal(url: &str, said: &str) -> MakeCloneError {
    let (url, reason) = (url.to_owned(), in_one_line(said));
    // A host whose key is another one than before may be another host, so nobody is told to accept that key.
    let is_unknown = reason.contains("Host key verification failed")
        && !reason.contains("IDENTIFICATION HAS CHANGED");
    if reason.contains("Permission denied (publickey") {
        MakeCloneError::KeyRefused { url, reason }
    } else if is_unknown {
        MakeCloneError::HostUnknown { url, reason }
    } else {
        MakeCloneError::NotCloned { url, reason }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A repository with one commit, below `root`.
    fn origin(root: &Path) -> String {
        let origin = root.join("origin");
        fs::create_dir_all(&origin).expect("a directory");
        for args in [
            &["init", "--quiet", "--initial-branch", "main"][..],
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                "first",
            ],
        ] {
            run_git_at(&origin, args).expect("git runs");
        }
        origin.display().to_string()
    }

    #[tokio::test]
    async fn a_clone_is_made_whole_and_leaves_nothing_else() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let origin = origin(root.path());
        let factory = root.path().join("kp");
        fs::create_dir_all(factory.join(".docs.cloning/half")).expect("a directory");

        clone(&origin, &factory.join("docs")).await.expect("cloned");

        let head = |path: &Path| run_git_at(path, &["rev-parse", "HEAD"]).expect("a commit");
        assert_eq!(head(&factory.join("docs")), head(Path::new(&origin)));
        assert_eq!(fs::read_dir(&factory).expect("read").count(), 1);
    }

    #[tokio::test]
    async fn a_clone_that_failed_leaves_nothing_and_says_why() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let gone = root.path().join("gone").display().to_string();
        let factory = root.path().join("kp");
        fs::create_dir_all(&factory).expect("a directory");

        let failed = clone(&gone, &factory.join("docs")).await;

        assert!(
            matches!(&failed, Err(MakeCloneError::NotCloned { reason, .. }) if !reason.is_empty()),
            "{failed:?}"
        );
        assert_eq!(fs::read_dir(&factory).expect("read").count(), 0);
    }

    #[tokio::test]
    async fn a_clone_never_takes_the_place_of_something_else() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let (partial, path) = (root.path().join(".docs.cloning"), root.path().join("docs"));
        fs::create_dir_all(&partial).expect("a directory");
        fs::create_dir_all(&path).expect("a directory");

        let moved = move_to(&partial, &path).await;

        assert_eq!(moved, Err(MakeCloneError::PathTaken { path: path.clone() }));
        assert!(partial.exists() && path.exists());
    }

    #[test]
    fn only_ssh_is_told_to_ask_nothing() {
        for (command, silent) in [
            ("ssh", Some("ssh -o BatchMode=yes")),
            (
                "/usr/bin/ssh -i ~/.ssh/work",
                Some("/usr/bin/ssh -i ~/.ssh/work -o BatchMode=yes"),
            ),
            ("plink -batch", None),
            ("", None),
        ] {
            assert_eq!(without_questions(command).as_deref(), silent, "{command}");
        }
    }

    #[test]
    fn what_git_said_repeats_no_secret() {
        let url = "https://github.com/acme/docs.git";

        let refused = refusal(
            url,
            "fatal: unable to access 'https://tom:hunter2@github.com/acme/docs.git/': no route\n\
             fatal: could not read Password for 'https://hunter2@github.com': no terminal\n",
        );

        assert_eq!(
            refused,
            MakeCloneError::NotCloned {
                url: url.into(),
                reason: "fatal: unable to access 'https://github.com/acme/docs.git/': no route fatal: could not read \
                         Password for 'https://github.com': no terminal"
                    .into(),
            }
        );
    }

    #[test]
    fn a_refused_key_and_an_unknown_host_are_told_apart() {
        let url = "git@github.com:acme/docs.git";
        let failed = "fatal: Could not read from remote repository.";

        let key = refusal(
            url,
            &format!("git@github.com: Permission denied (publickey).\n{failed}\n\n"),
        );
        let host = refusal(url, &format!("Host key verification failed.\r\n{failed}"));
        let changed = refusal(
            url,
            &format!(
                "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed.\n{failed}"
            ),
        );

        assert_eq!(
            key,
            MakeCloneError::KeyRefused {
                url: url.into(),
                reason: format!("git@github.com: Permission denied (publickey). {failed}"),
            }
        );
        assert!(matches!(host, MakeCloneError::HostUnknown { .. }), "{host}");
        assert!(
            matches!(changed, MakeCloneError::NotCloned { .. }),
            "{changed}"
        );
    }
}
