//! Making a clone: next to where it goes, and there only once it is whole.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use komrade_git::command::run_git_at;
use komrade_workspaces::MakeCloneError;
use tokio::process::Command;

/// The seconds that a host may take to answer before it counts as gone.
const PATIENCE: u32 = 60;

/// The seconds over HTTPS with nothing received at all after which a clone is given up. A host that is still at work
/// on a large repository sends something every few seconds.
const SILENCE: u32 = 300;

/// Clones `url` to `path`, where nothing is.
pub(crate) async fn clone(url: &str, path: &Path) -> Result<(), MakeCloneError> {
    let Some(partial) = partial(path) else {
        let reason = format!("`{}` names no directory", path.display());
        return Err(not_cloned(url, reason));
    };
    let made = clone_over(&partial, url, path).await;
    if made.is_err()
        && let Err(error) = remove(&partial).await
    {
        tracing::warn!(%error, path = %partial.display(), "what is left of a clone could not be removed");
    }
    made
}

/// Clones `url` to `partial`, and moves that to `path`.
async fn clone_over(partial: &Path, url: &str, path: &Path) -> Result<(), MakeCloneError> {
    // What a clone left that was broken off.
    remove(partial)
        .await
        .map_err(|error| not_cloned(url, error))?;
    let (at, from) = (partial.to_owned(), url.to_owned());
    let settings = tokio::task::spawn_blocking(move || Settings::read(&at, &from))
        .await
        .map_err(|error| not_cloned(url, error))?
        .map_err(|reason| not_cloned(url, reason))?;
    remove(partial)
        .await
        .map_err(|error| not_cloned(url, error))?;

    let output = git_clone(url, partial, settings)
        .output()
        .await
        .map_err(|error| not_cloned(url, error))?;
    if !output.status.success() {
        return Err(refusal(url, &String::from_utf8_lossy(&output.stderr)));
    }
    move_to(partial, url, path).await
}

fn not_cloned(url: &str, reason: impl ToString) -> MakeCloneError {
    MakeCloneError::NotCloned {
        url: url.into(),
        reason: in_one_line(&reason.to_string()),
    }
}

/// The command that clones `url` to `partial` and cannot ask for anything.
fn git_clone(url: &str, partial: &Path, settings: Settings) -> Command {
    let mut git = Command::new("git");
    for setting in settings.git {
        git.args(["-c", &setting]);
    }
    // The user may have git call it otherwise, and the repository of a clone is read from its `origin`.
    git.args(["clone", "--quiet", "--origin", "origin", "--", url])
        .arg(partial)
        .stdin(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("GCM_INTERACTIVE", "never")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .kill_on_drop(true);
    if let Some(ssh) = settings.ssh {
        git.env("GIT_SSH_COMMAND", ssh);
    }
    without_terminal(&mut git);
    git
}

/// Has `command` run in a session of its own, which has no terminal: whatever it starts has nowhere to ask.
fn without_terminal(command: &mut Command) {
    let leave = || rustix::process::setsid().map(|_| ()).map_err(Into::into);
    // SAFETY: between the fork and the exec only what is safe in a signal handler may run, and this is one system
    // call, which allocates nothing and takes no lock.
    unsafe {
        command.pre_exec(leave);
    }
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
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Moves the clone of `url` at `partial` to `path`, unless something came there meanwhile: a move would replace a
/// directory that is empty.
async fn move_to(partial: &Path, url: &str, path: &Path) -> Result<(), MakeCloneError> {
    let taken = || MakeCloneError::PathTaken { path: path.into() };
    if path.symlink_metadata().is_ok() {
        return Err(taken());
    }
    tokio::fs::rename(partial, path)
        .await
        .map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists | ErrorKind::DirectoryNotEmpty | ErrorKind::NotADirectory => {
                taken()
            }
            _ => not_cloned(url, error),
        })
}

/// What is added to the user's own settings of git for a clone.
#[derive(Debug, Default)]
struct Settings {
    /// The command to reach a host with over SSH. None leaves git the one it takes itself.
    ssh: Option<String>,
    /// Settings of git, each as `name=value`.
    git: Vec<String>,
}

impl Settings {
    /// Those for a clone of `url`: ssh asks for nothing, and a host that stops answering is given up, unless the user
    /// said how long to wait.
    ///
    /// What the user set may hold for the repositories in some directory or from some host only. So it is read in a
    /// repository at `directory`, where the clone is made, which this makes.
    fn read(directory: &Path, url: &str) -> Result<Self, String> {
        let git = |args: &[&str]| run_git_at(directory, args).map_err(|error| error.to_string());
        std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
        git(&["init", "--quiet"])?;
        git(&["config", "remote.origin.url", url])?;
        // The user may have git replace the URL. It asks no host for this.
        let reached = git(&["ls-remote", "--get-url", "origin"])?;

        // Reading a setting fails when it is not set.
        let is_set = |name| git(&["config", "--get-urlmatch", name, &reached]).is_ok();
        let has_patience = is_set("http.lowSpeedLimit") || is_set("http.lowSpeedTime");
        let variable = |name| std::env::var(name).ok().filter(|text| !text.is_empty());
        let command = variable("GIT_SSH_COMMAND")
            .or_else(|| git(&["config", "--get", "core.sshCommand"]).ok())
            .or_else(|| variable("GIT_SSH").is_none().then(|| "ssh".to_owned()));
        Ok(Self {
            ssh: command
                .and_then(|command| without_questions(&command))
                .map(|command| {
                    match ssh_destination(&reached).and_then(|to| ssh_settings(&command, to)) {
                        Some(settings) => with_patience(&command, &settings),
                        None => command,
                    }
                }),
            git: if has_patience {
                Vec::new()
            } else {
                vec![
                    "http.lowSpeedLimit=1".into(),
                    format!("http.lowSpeedTime={SILENCE}"),
                ]
            },
        })
    }
}

/// `command` with the option that has `ssh` fail where it would ask. None when it starts another program, which need
/// not know that option.
fn without_questions(command: &str) -> Option<String> {
    let program = command.split_whitespace().next()?;
    (Path::new(program).file_name()? == "ssh").then(|| format!("{command} -o BatchMode=yes"))
}

/// Where ssh connects to for `url`, as ssh takes it. None when git does not reach it over SSH.
fn ssh_destination(url: &str) -> Option<&str> {
    match url.split_once("://") {
        Some((scheme, rest)) if scheme == "ssh" => {
            let authority = rest
                .split_once('/')
                .map_or(rest, |(authority, _)| authority);
            Some(&url[..scheme.len() + "://".len() + authority.len()])
        }
        Some(_) => None,
        None => url
            .split_once(':')
            .map(|(host, _)| host)
            .filter(|host| !host.contains('/')),
    }
}

/// Every setting that `command`, an `ssh`, has for `destination`, one in a line. It connects to nothing.
fn ssh_settings(command: &str, destination: &str) -> Option<String> {
    let output = std::process::Command::new("sh")
        .args([
            "-c",
            &format!("{command} -G \"$@\""),
            "ssh",
            "--",
            destination,
        ])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `command`, an `ssh`, with the options that have it give up a host which does not answer, where its `settings` do
/// not say how long it waits. An option of a command wins over the user's own file, so none is added next to one there.
fn with_patience(command: &str, settings: &str) -> String {
    let mut command = command.to_owned();
    for (option, unset) in [
        ("ConnectTimeout", "connecttimeout none"),
        ("ServerAliveInterval", "serveraliveinterval 0"),
    ] {
        if settings.lines().any(|line| line.trim() == unset) {
            command.push_str(&format!(" -o {option}={PATIENCE}"));
        }
    }
    command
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

        let moved = move_to(&partial, "git@github.com:acme/docs.git", &path).await;

        assert_eq!(moved, Err(MakeCloneError::PathTaken { path: path.clone() }));
        assert!(partial.exists() && path.exists());
    }

    #[tokio::test]
    async fn a_clone_that_cannot_be_moved_says_the_real_reason() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let url = "git@github.com:acme/docs.git";

        let moved = move_to(&root.path().join("gone"), url, &root.path().join("docs")).await;

        assert!(
            matches!(moved, Err(MakeCloneError::NotCloned { .. })),
            "{moved:?}"
        );
    }

    #[tokio::test]
    async fn the_remote_of_a_clone_is_origin_whatever_the_user_calls_it() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let (origin, partial) = (origin(root.path()), root.path().join(".docs.cloning"));

        let output = git_clone(&origin, &partial, Settings::default())
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "clone.defaultRemoteName")
            .env("GIT_CONFIG_VALUE_0", "upstream")
            .output()
            .await
            .expect("git runs");

        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            run_git_at(&partial, &["remote"]).expect("the remotes"),
            "origin"
        );
    }

    #[tokio::test]
    async fn a_command_without_terminal_leads_a_session_of_its_own() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo $$; ps -o pgid= -p $$"]);
        without_terminal(&mut command);

        let output = command.output().await.expect("it runs");

        let said = String::from_utf8_lossy(&output.stdout);
        let numbers: Vec<&str> = said.split_whitespace().collect();
        assert!(
            matches!(numbers.as_slice(), [process, group] if process == group),
            "{output:?}"
        );
    }

    #[test]
    fn a_host_over_ssh_is_given_up_unless_the_user_said_when() {
        let settings = "user git\nconnecttimeout none\nserveraliveinterval 0\n";
        let own = "user git\nconnecttimeout 5\nserveraliveinterval 15\n";

        assert_eq!(
            with_patience("ssh", settings),
            "ssh -o ConnectTimeout=60 -o ServerAliveInterval=60"
        );
        assert_eq!(with_patience("ssh", own), "ssh");
    }

    #[test]
    fn the_destination_of_ssh_is_read_from_its_urls_alone() {
        for (url, destination) in [
            ("git@github.com:acme/docs.git", Some("git@github.com")),
            (
                "ssh://git@github.com:2222/acme/docs",
                Some("ssh://git@github.com:2222"),
            ),
            ("https://github.com/acme/docs", None),
            ("/srv/git/docs", None),
        ] {
            assert_eq!(ssh_destination(url), destination, "{url}");
        }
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
