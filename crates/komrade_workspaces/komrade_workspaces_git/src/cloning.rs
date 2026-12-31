//! Making a clone, next to where it goes, and there only once it is whole, and fetching one branch into a clone.

use std::io::ErrorKind;
use std::path::Path;
use std::pin::pin;
use std::process::Stdio;
use std::time::Duration;

use komrade_git::command::run_git_at;
use komrade_kernel::BranchName;
use komrade_workspaces::{FetchBranchError, MakeCloneError};
use rustix::process::{Pid, Signal, kill_process_group};
use tokio::process::Command;
use tokio::time::timeout;

use crate::partial::Partial;

/// The seconds that a host may take to answer before it counts as gone.
const PATIENCE: u32 = 60;

/// The seconds over HTTPS with nothing received at all after which a clone is given up. A host that is still at work
/// on a large repository sends something every few seconds.
const SILENCE: u32 = 300;

/// How long ssh may take to say its settings: the user's configuration may have it run a program for that.
const SETTINGS_WITHIN: Duration = Duration::from_secs(10);

/// Clones `url` to `path`, where nothing is.
pub(crate) async fn clone(url: &str, path: &Path) -> Result<(), MakeCloneError> {
    let wanted = path.to_owned();
    let partial = blocking(move || Partial::make(&wanted))
        .await
        .map_err(|reason| not_cloned(url, reason))?;
    let made = clone_over(&partial, url, path).await;
    let left = partial.directory().to_owned();
    if let Err(reason) = blocking(move || partial.remove()).await {
        tracing::warn!(%reason, path = %left.display(), "what is left of a clone could not be removed");
    }
    made
}

/// Fetches `branch` from the `origin` of the clone at `clone`, and changes nothing else in it.
pub(crate) async fn fetch(clone: &Path, branch: &BranchName) -> Result<(), FetchBranchError> {
    let not_fetched = |reason: &str| FetchBranchError {
        reason: in_one_line(reason),
    };
    let at = clone.to_owned();
    let configured = blocking(move || Configured::of(&at)).await;
    let configured = configured.map_err(|reason| not_fetched(&reason))?;
    let mut git = git_that_never_asks(Settings::of(configured).await);
    git.arg("-C").arg(clone).args([
        "fetch",
        "--quiet",
        "--no-tags",
        "--no-write-fetch-head",
        "--no-recurse-submodules",
        "--no-auto-maintenance",
        "origin",
        &format!("+refs/heads/{branch}:refs/remotes/origin/{branch}"),
    ]);
    let output = git.output().await;
    let output = output.map_err(|error| not_fetched(&error.to_string()))?;
    if output.status.success() {
        return Ok(());
    }
    Err(not_fetched(&String::from_utf8_lossy(&output.stderr)))
}

/// Clones `url` in `partial`, and moves that to `path`.
async fn clone_over(partial: &Partial, url: &str, path: &Path) -> Result<(), MakeCloneError> {
    let clone = partial.clone_path();
    let settings = Settings::read(&clone, url)
        .await
        .map_err(|reason| not_cloned(url, reason))?;
    tokio::fs::remove_dir_all(&clone)
        .await
        .map_err(|error| not_cloned(url, error))?;

    let mut git = git_clone(url, &clone, settings);
    partial
        .hold_in(&mut git)
        .map_err(|error| not_cloned(url, error))?;
    let output = git.output().await.map_err(|error| not_cloned(url, error))?;
    if !output.status.success() {
        return Err(refusal(url, &String::from_utf8_lossy(&output.stderr)));
    }
    move_to(&clone, url, path).await
}

/// What `work` gives, done on Tokio's blocking pool, or why it failed.
async fn blocking<T, E>(work: impl FnOnce() -> Result<T, E> + Send + 'static) -> Result<T, String>
where
    T: Send + 'static,
    E: ToString + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

fn not_cloned(url: &str, reason: impl ToString) -> MakeCloneError {
    MakeCloneError::NotCloned {
        url: url.into(),
        reason: in_one_line(&reason.to_string()),
    }
}

/// The command that clones `url` to `partial` and cannot ask for anything.
fn git_clone(url: &str, partial: &Path, settings: Settings) -> Command {
    let mut git = git_that_never_asks(settings);
    // The user may have git call it otherwise, and the repository of a clone is read from its `origin`.
    git.args(["clone", "--quiet", "--origin", "origin", "--", url])
        .arg(partial);
    git
}

/// Git with `settings`, before it is told what to do, which cannot ask for anything.
fn git_that_never_asks(settings: Settings) -> Command {
    let mut git = Command::new("git");
    for setting in settings.git {
        git.args(["-c", &setting]);
    }
    git.stdin(Stdio::null())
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

/// What the user's own configuration says of reaching one URL.
struct Configured {
    /// The URL that git reaches, which the user may have it take in place of the one it is handed.
    reached: String,
    /// The `ssh` that reaches it and asks for nothing. None leaves git the program it takes itself.
    ssh: Option<String>,
    /// Whether it says how long git waits over HTTPS.
    has_patience: bool,
}

impl Settings {
    /// Those for a clone of `url`: ssh asks for nothing, and a host that stops answering is given up, unless the user
    /// said how long to wait.
    ///
    /// What the user set may hold for the repositories in some directory or from some host only. So it is read in a
    /// repository at `directory`, where the clone is made, which this makes.
    async fn read(directory: &Path, url: &str) -> Result<Self, String> {
        let (at, from) = (directory.to_owned(), url.to_owned());
        let configured = blocking(move || Configured::read(&at, &from)).await?;
        Ok(Self::of(configured).await)
    }

    /// Those for a repository where the user's own configuration says what is `configured`.
    async fn of(configured: Configured) -> Self {
        let ssh = match (configured.ssh, ssh_destination(&configured.reached)) {
            (Some(command), Some(destination)) => {
                let settings = ssh_settings(&command, &destination, SETTINGS_WITHIN).await;
                Some(with_patience(&command, settings.as_deref()))
            }
            (command, _) => command,
        };
        let git = if configured.has_patience {
            Vec::new()
        } else {
            vec![
                "http.lowSpeedLimit=1".into(),
                format!("http.lowSpeedTime={SILENCE}"),
            ]
        };
        Self { ssh, git }
    }
}

impl Configured {
    /// What it says of `url` in a repository at `directory`, which this makes.
    fn read(directory: &Path, url: &str) -> Result<Self, String> {
        let git = |args: &[&str]| run_git_at(directory, args).map_err(|error| error.to_string());
        std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
        git(&["init", "--quiet"])?;
        git(&["config", "remote.origin.url", url])?;
        Self::of(directory)
    }

    /// What it says of the `origin` of the repository at `directory`.
    fn of(directory: &Path) -> Result<Self, String> {
        let git = |args: &[&str]| run_git_at(directory, args).map_err(|error| error.to_string());
        // It asks no host for this.
        let reached = git(&["ls-remote", "--get-url", "origin"])?;

        // Reading a setting fails when it is not set.
        let is_set = |name| git(&["config", "--get-urlmatch", name, &reached]).is_ok();
        let variable = |name| std::env::var(name).ok().filter(|text| !text.is_empty());
        let command = variable("GIT_SSH_COMMAND")
            .or_else(|| git(&["config", "--get", "core.sshCommand"]).ok())
            .or_else(|| variable("GIT_SSH").is_none().then(|| "ssh".to_owned()));
        Ok(Self {
            has_patience: is_set("http.lowSpeedLimit") || is_set("http.lowSpeedTime"),
            ssh: command.and_then(|command| without_questions(&command)),
            reached,
        })
    }
}

/// `command` with the option that has `ssh` fail where it would ask. None when it starts another program, which need
/// not know that option.
fn without_questions(command: &str) -> Option<String> {
    let program = command.split_whitespace().next()?;
    (Path::new(program).file_name()? == "ssh").then(|| format!("{command} -o BatchMode=yes"))
}

/// The arguments with which git has ssh connect for `url`. None when git does not reach it over SSH.
///
/// They are not the URL itself: ssh takes no IPv6 address in one.
fn ssh_destination(url: &str) -> Option<Vec<String>> {
    let (authority, port) = match url.split_once("://") {
        Some(("ssh" | "git+ssh" | "ssh+git", rest)) => {
            let authority = rest
                .split_once('/')
                .map_or(rest, |(authority, _)| authority);
            let host_at = authority.rfind('@').map_or(0, |at| at + 1);
            // An IPv6 address is in brackets, and has `:` in it.
            let address_ends = authority.rfind(']').unwrap_or(host_at);
            match authority[address_ends..].split_once(':') {
                Some((host, port)) => (&authority[..address_ends + host.len()], port),
                None => (authority, ""),
            }
        }
        Some(_) => return None,
        None => (
            url.split_once(':')
                .map(|(host, _)| host)
                .filter(|host| !host.contains('/'))?,
            "",
        ),
    };
    let mut arguments = Vec::new();
    if !port.is_empty() {
        arguments.extend(["-p".to_owned(), port.to_owned()]);
    }
    arguments.extend(["--".to_owned(), authority.replace(['[', ']'], "")]);
    Some(arguments)
}

/// Every setting that `command`, an `ssh`, has for `destination`, one in a line. It connects to nothing. None when it
/// does not say them `within` that time.
async fn ssh_settings(command: &str, destination: &[String], within: Duration) -> Option<String> {
    let mut ssh = Command::new("sh");
    ssh.args(["-c", &format!("{command} -G \"$@\""), "ssh"])
        .args(destination)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("SSH_ASKPASS_REQUIRE", "never")
        .kill_on_drop(true);
    without_terminal(&mut ssh);
    let ssh = ssh.spawn().ok()?;
    let group = ssh
        .id()
        .and_then(|id| Pid::from_raw(i32::try_from(id).ok()?));
    let mut output = pin!(ssh.wait_with_output());
    let Ok(output) = timeout(within, &mut output).await else {
        // With its session goes the program that the user's configuration had it run.
        if let Some(Err(error)) = group.map(|group| kill_process_group(group, Signal::KILL)) {
            tracing::debug!(%error, "an ssh that did not say its settings could not be ended");
        }
        return None;
    };
    let output = output.ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `command`, an `ssh`, with the options that have it give up a host which does not answer, where its `settings` do
/// not say how long it waits. An option of a command wins over the user's own file, so none is added next to one there.
///
/// When its settings are not known both are added: a wait that is not the user's is better than one without an end.
/// Of an option that `command` has already, ssh takes the first.
fn with_patience(command: &str, settings: Option<&str>) -> String {
    let mut command = command.to_owned();
    for (option, unset) in [
        ("ConnectTimeout", "connecttimeout none"),
        ("ServerAliveInterval", "serveraliveinterval 0"),
    ] {
        if settings.is_none_or(|settings| settings.lines().any(|line| line.trim() == unset)) {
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
    use std::io::{BufRead as _, BufReader, Read as _};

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
                // Its upkeep would go on in the background, in a directory that the test removes.
                "-c",
                "maintenance.auto=false",
                "-c",
                "gc.auto=0",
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
        let project = root.path().join("kp");
        fs::create_dir_all(&project).expect("a directory");

        clone(&origin, &project.join("docs")).await.expect("cloned");

        let head = |path: &Path| run_git_at(path, &["rev-parse", "HEAD"]).expect("a commit");
        assert_eq!(head(&project.join("docs")), head(Path::new(&origin)));
        assert_eq!(fs::read_dir(&project).expect("read").count(), 1);
    }

    #[tokio::test]
    async fn one_branch_is_fetched_and_the_branches_of_the_clone_stay() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let origin = origin(root.path());
        let docs = root.path().join("docs");
        clone(&origin, &docs).await.expect("cloned");
        for branch in ["fix/uploads", "other"] {
            run_git_at(Path::new(&origin), &["branch", branch]).expect("git runs");
        }
        let refs = || {
            let format = "--format=%(refname)";
            run_git_at(
                &docs,
                &["for-each-ref", format, "refs/heads", "refs/remotes"],
            )
            .expect("git runs")
        };
        let before = refs();
        let branch = |text: &str| BranchName::new(text).expect("a branch");

        let gone = fetch(&docs, &branch("gone")).await;
        let after_gone = refs();
        fetch(&docs, &branch("fix/uploads")).await.expect("fetched");

        assert!(gone.is_err_and(|error| !error.reason.is_empty()));
        assert_eq!(after_gone, before);
        let new: Vec<_> = refs()
            .lines()
            .filter(|line| !before.lines().any(|known| known == *line))
            .map(str::to_owned)
            .collect();
        assert_eq!(new, ["refs/remotes/origin/fix/uploads"]);
    }

    #[tokio::test]
    async fn a_clone_that_failed_leaves_nothing_and_says_why() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let gone = root.path().join("gone").display().to_string();
        let project = root.path().join("kp");
        fs::create_dir_all(&project).expect("a directory");

        let failed = clone(&gone, &project.join("docs")).await;

        assert!(
            matches!(&failed, Err(MakeCloneError::NotCloned { reason, .. }) if !reason.is_empty()),
            "{failed:?}"
        );
        assert_eq!(fs::read_dir(&project).expect("read").count(), 0);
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
            with_patience("ssh", Some(settings)),
            "ssh -o ConnectTimeout=60 -o ServerAliveInterval=60"
        );
        assert_eq!(with_patience("ssh", Some(own)), "ssh");
        assert_eq!(
            with_patience("ssh", None),
            "ssh -o ConnectTimeout=60 -o ServerAliveInterval=60",
            "an ssh that did not say its settings"
        );
    }

    #[test]
    fn ssh_is_handed_the_destination_that_git_hands_it() {
        let arguments = |url| ssh_destination(url).map(|arguments| arguments.join(" "));

        for (url, destination) in [
            ("git@github.com:acme/docs.git", "-- git@github.com"),
            ("ssh://github.com/acme/docs", "-- github.com"),
            (
                "ssh://git@github.com:2222/acme/docs",
                "-p 2222 -- git@github.com",
            ),
            ("ssh://git@[::1]/acme/docs", "-- git@::1"),
            ("ssh://git@[::1]:2222/acme/docs", "-p 2222 -- git@::1"),
        ] {
            assert_eq!(arguments(url).as_deref(), Some(destination), "{url}");
        }
        assert_eq!(arguments("https://github.com/acme/docs"), None);
        assert_eq!(arguments("/srv/git/docs"), None);
    }

    #[tokio::test]
    async fn ssh_says_its_settings_for_an_ipv6_address_too() {
        let destination = ssh_destination("ssh://git@[::1]:2222/acme/docs").expect("over SSH");

        let settings = ssh_settings("ssh -F /dev/null", &destination, SETTINGS_WITHIN).await;

        let settings = settings.expect("its settings");
        assert!(settings.contains("hostname ::1\n"), "{settings}");
        assert!(settings.contains("port 2222\n"), "{settings}");
    }

    /// The time of the test stands still until what the ssh started runs, and nothing but that holds the pipe open.
    #[tokio::test(start_paused = true)]
    async fn an_ssh_that_does_not_say_its_settings_is_ended_with_what_it_started() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let pipe = root.path().join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.expect("mkfifo runs").success());
        let command = format!(
            "(echo started; sleep 60; echo late) > '{}'; true",
            pipe.display()
        );
        let (says, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut said = BufReader::new(fs::File::open(pipe).expect("a pipe"));
            let mut line = String::new();
            said.read_line(&mut line).expect("read");
            let _ = says.send((line, said));
        });
        // The pipe opens only once the ssh runs, and a limit by the time of the test would stand still with it.
        let started =
            tokio::task::spawn_blocking(move || heard.recv_timeout(Duration::from_secs(20)));

        let settings = ssh_settings(&command, &[], Duration::from_millis(100)).await;

        assert_eq!(settings, None);
        let (line, mut said) = started
            .await
            .expect("it is waited for")
            .expect("it started");
        assert_eq!(line, "started\n");
        let mut rest = String::new();
        said.read_to_string(&mut rest).expect("read");
        assert_eq!(rest, "", "it went on");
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
