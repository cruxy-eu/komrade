//! A bare clone that komrade keeps for itself: it starts empty, and holds what was fetched into it.
//!
//! Review reads every diff in such a clone, so it never reads a working tree and writes into no clone of the user.
//! Everything here runs the `git` command, and waits for it:
//!
//! - A fetch has to bring whole commits, so that a diff reads without the network later.
//!   The `git` command does that with the credentials and the URL rewrites of the user's own configuration,
//!   which a fetch through a library would have to find again.
//! - A diff has to be the text that `git diff` writes, renames and binary files included: it is what
//!   `komrade_review_diff` reads.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use exn::{Exn, ResultExt};

/// A bare clone on disk, which komrade alone writes.
///
/// It has no remote and no branch of its own: each [fetch](Self::fetch) names the address it fetches from and the
/// refs it wants, and what is to stay is [kept](Self::keep) under a ref.
/// It never collects garbage by itself, so a commit that was fetched stays readable.
#[derive(Debug, Clone)]
pub struct BareClone {
    path: PathBuf,
    /// Settings of git for every command, each as `-c key=value`.
    options: Vec<(String, String)>,
}

/// One ref of a remote to fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchRef {
    /// The ref on the remote, in full: `refs/pull/104/head`.
    pub remote: String,
    /// The ref of the clone that follows it, in full, also when the remote rewrote its history.
    /// `None` fetches the commits and keeps them under no ref.
    pub local: Option<String>,
}

/// One commit, as `git log` tells of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    /// The hash of the commit, in full.
    pub id: String,
    /// The first line of its message.
    pub title: String,
    /// The name of its author.
    pub author: String,
    /// When it was written, in seconds since the Unix epoch.
    pub authored_at: i64,
}

/// Why a bare clone could not be made or read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BareCloneError {
    /// There is no bare clone at the path, and none could be made there.
    #[error("no bare clone could be made at `{path}`")]
    NotMade { path: PathBuf },
    /// git could not do what it was asked in the clone.
    #[error("git failed in the bare clone at `{path}`")]
    Failed { path: PathBuf },
}

/// Why a fetch brought nothing into a bare clone.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// The address did not answer: there is no network, it names no repository, or it let nobody in.
    #[error("`{address}` cannot be reached")]
    Unreachable { address: String },
    /// The remote answered, and has no such ref.
    #[error("`{address}` has no ref `{reference}`")]
    RefNotFound { address: String, reference: String },
    /// The remote answered, and git could not write what it sent into the clone.
    #[error("git could not fetch into the bare clone at `{path}`")]
    Failed { path: PathBuf },
}

/// A `git` command that failed, with what it wrote: the cause below an error of this module.
#[derive(Debug, thiserror::Error)]
#[error("`git {arguments}` failed: {stderr}")]
struct GitFailed {
    arguments: String,
    stderr: String,
}

impl BareClone {
    /// Opens the bare clone at `path`, and makes an empty one there when there is none.
    ///
    /// `options` are settings of git that every command of the clone runs with, such as how it signs in.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::NotMade`] when there is no clone and none could be made.
    pub fn open(
        path: impl Into<PathBuf>,
        options: impl IntoIterator<Item = (String, String)>,
    ) -> exn::Result<Self, BareCloneError> {
        let clone = Self {
            path: path.into(),
            options: options.into_iter().collect(),
        };
        if clone.path.join("HEAD").is_file() {
            return Ok(clone);
        }
        let not_made = || BareCloneError::NotMade {
            path: clone.path.clone(),
        };
        std::fs::create_dir_all(&clone.path).or_raise(not_made)?;
        let mut init = Command::new("git");
        init.args(["init", "--bare", "--quiet"]).arg(&clone.path);
        run(init).or_raise(not_made)?;
        // A fetch would otherwise prune, after a while, the commits of a head that was pushed over.
        clone.run(&["config", "gc.auto", "0"]).or_raise(not_made)?;
        Ok(clone)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Fetches `refs` from the repository at `address`, with every commit they reach and no tag.
    ///
    /// It never asks for a password: an address that wants one that git does not have is unreachable.
    ///
    /// # Errors
    ///
    /// [`FetchError::Unreachable`] when the address does not answer,
    /// [`FetchError::RefNotFound`] when it answers and lacks one of the refs,
    /// and [`FetchError::Failed`] when the clone could not take what it sent.
    pub fn fetch(&self, address: &str, refs: &[FetchRef]) -> exn::Result<(), FetchError> {
        let unreachable = || FetchError::Unreachable {
            address: address.to_owned(),
        };
        // An address that starts with a dash would be read as an option of git.
        if address.starts_with('-') || refs.iter().any(|reference| !is_full_ref(reference)) {
            exn::bail!(unreachable());
        }
        let refspecs: Vec<String> = refs
            .iter()
            .map(|reference| match &reference.local {
                Some(local) => format!("+{}:{local}", reference.remote),
                None => reference.remote.clone(),
            })
            .collect();
        let mut fetch = vec!["fetch", "--quiet", "--no-tags", "--no-recurse-submodules"];
        fetch.push(address);
        fetch.extend(refspecs.iter().map(String::as_str));
        let Err(failure) = self.run(&fetch) else {
            return Ok(());
        };
        // What git wrote is for people, and changes. Asking the remote which refs it has says what went wrong.
        let mut list = vec!["ls-remote", "--refs", address];
        list.extend(refs.iter().map(|reference| reference.remote.as_str()));
        let Ok(listed) = self.run(&list) else {
            return Err(failure.raise(unreachable()));
        };
        let has = |reference: &FetchRef| {
            listed
                .lines()
                .any(|line| line.split('\t').nth(1) == Some(reference.remote.as_str()))
        };
        Err(match refs.iter().find(|reference| !has(reference)) {
            Some(missing) => failure.raise(FetchError::RefNotFound {
                address: address.to_owned(),
                reference: missing.remote.clone(),
            }),
            None => failure.raise(FetchError::Failed {
                path: self.path.clone(),
            }),
        })
    }

    /// Keeps `commit` under `reference`, a ref of the clone in full, so the commit and its history stay.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::Failed`] when the clone lacks the commit, or the ref could not be written.
    pub fn keep(&self, commit: &str, reference: &str) -> exn::Result<(), BareCloneError> {
        self.run(&["update-ref", reference, commit])
            .or_raise(|| self.failed())?;
        Ok(())
    }

    /// The commit that `revision` names in the clone: a ref, or the hash of a commit. `None` when the clone has
    /// none of that name.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::Failed`] when git could not be asked.
    pub fn commit(&self, revision: &str) -> exn::Result<Option<String>, BareCloneError> {
        let commit = format!("{revision}^{{commit}}");
        let output = self
            .output(&[
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &commit,
            ])
            .or_raise(|| self.failed())?;
        Ok(output.status.success().then(|| text(&output.stdout)))
    }

    /// The best common ancestor of two commits: where the history of `one` left the history of `other`.
    /// `None` when they share no history.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::Failed`] when the clone lacks one of them, or git could not be asked.
    pub fn merge_base(
        &self,
        one: &str,
        other: &str,
    ) -> exn::Result<Option<String>, BareCloneError> {
        let arguments = ["merge-base", "--end-of-options", one, other];
        let output = self.output(&arguments).or_raise(|| self.failed())?;
        match output.status.code() {
            Some(0) => Ok(Some(text(&output.stdout))),
            // git exits with 1 for two commits that have no common ancestor.
            Some(1) => Ok(None),
            _ => Err(failed(&arguments, &output).raise(self.failed())),
        }
    }

    /// The commits that `head` has and `base` has not, the oldest first.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::Failed`] when the clone lacks one of the two, or git could not be asked.
    pub fn commits_between(
        &self,
        base: &str,
        head: &str,
    ) -> exn::Result<Vec<CommitInfo>, BareCloneError> {
        /// What ends a field, and what ends a commit: neither is in a name or in the first line of a message.
        const FIELD: char = '\u{1f}';
        const COMMIT: char = '\u{1e}';
        let range = format!("{base}..{head}");
        let log = self
            .run(&[
                "log",
                "--reverse",
                "--topo-order",
                "--format=%H%x1f%at%x1f%an%x1f%s%x1e",
                "--end-of-options",
                &range,
            ])
            .or_raise(|| self.failed())?;
        Ok(log
            .split(COMMIT)
            .filter_map(|commit| {
                let mut fields = commit.trim_start_matches('\n').splitn(4, FIELD);
                Some(CommitInfo {
                    id: fields.next().filter(|id| !id.is_empty())?.to_owned(),
                    authored_at: fields.next()?.parse().ok()?,
                    author: fields.next()?.to_owned(),
                    title: fields.next()?.to_owned(),
                })
            })
            .collect())
    }

    /// What changes from `base` to `head`, as one patch in the unified format: the text that `git diff` writes,
    /// whatever the configuration of the user says about how a diff looks.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::Failed`] when the clone lacks one of the two, or git could not be asked.
    pub fn diff(&self, base: &str, head: &str) -> exn::Result<String, BareCloneError> {
        let output = self
            .succeeded(&[
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--find-renames",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--end-of-options",
                base,
                head,
            ])
            .or_raise(|| self.failed())?;
        // A patch is bytes, and a line of a file may be no UTF-8: such a line is read with a mark in its place.
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn failed(&self) -> BareCloneError {
        BareCloneError::Failed {
            path: self.path.clone(),
        }
    }

    /// Runs git in the clone, and returns what it wrote, without the whitespace around it.
    fn run(&self, arguments: &[&str]) -> exn::Result<String, GitFailed> {
        let output = self.succeeded(arguments)?;
        Ok(text(&output.stdout))
    }

    /// Runs git in the clone. A command that exits with a failure is an error.
    fn succeeded(&self, arguments: &[&str]) -> exn::Result<Output, GitFailed> {
        let output = self.output(arguments)?;
        if output.status.success() {
            Ok(output)
        } else {
            Err(failed(arguments, &output))
        }
    }

    /// Runs git in the clone, and returns how it ended.
    fn output(&self, arguments: &[&str]) -> exn::Result<Output, GitFailed> {
        let mut git = Command::new("git");
        git.arg("--git-dir").arg(&self.path);
        for (key, value) in &self.options {
            git.args(["-c", &format!("{key}={value}")]);
        }
        git.args(arguments);
        output(git).or_raise(|| GitFailed {
            arguments: arguments.join(" "),
            stderr: "git could not be run".to_owned(),
        })
    }
}

/// Whether both names of a ref to fetch are refs in full, which git reads as nothing else.
fn is_full_ref(reference: &FetchRef) -> bool {
    let full = |name: &str| name.starts_with("refs/") && !name.contains([':', ' ', '+']);
    full(&reference.remote) && reference.local.as_deref().is_none_or(full)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_owned()
}

fn failed(arguments: &[&str], output: &Output) -> Exn<GitFailed> {
    Exn::new(GitFailed {
        arguments: arguments.join(" "),
        stderr: text(&output.stderr),
    })
}

/// Runs a git command that must succeed, outside any clone.
fn run(git: Command) -> exn::Result<(), GitFailed> {
    let arguments = format!("{:?}", git.get_args().collect::<Vec<_>>());
    let output = output(git).or_raise(|| GitFailed {
        arguments: arguments.clone(),
        stderr: "git could not be run".to_owned(),
    })?;
    if output.status.success() {
        Ok(())
    } else {
        exn::bail!(GitFailed {
            arguments,
            stderr: text(&output.stderr),
        })
    }
}

/// Runs `git` and waits for it. It has no terminal to ask on, and it answers in one language.
fn output(mut git: Command) -> std::io::Result<Output> {
    git.env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    /// A repository to fetch from, with a working tree, in a directory of its own.
    struct Remote {
        directory: TempDir,
    }

    impl Remote {
        fn new() -> Self {
            let remote = Self {
                directory: tempfile::tempdir().expect("a directory"),
            };
            remote.git(&["init", "--quiet", "--initial-branch=main"]);
            remote
        }

        fn address(&self) -> String {
            self.directory.path().display().to_string()
        }

        fn git(&self, arguments: &[&str]) -> String {
            let output = Command::new("git")
                .arg("-C")
                .arg(self.directory.path())
                .args([
                    "-c",
                    "user.name=Ada",
                    "-c",
                    "user.email=ada@example.com",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(arguments)
                .env("GIT_AUTHOR_DATE", "2026-11-28T09:14:02Z")
                .env("GIT_COMMITTER_DATE", "2026-11-28T09:14:02Z")
                .output()
                .expect("git runs");
            assert!(
                output.status.success(),
                "git {arguments:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            text(&output.stdout)
        }

        /// Writes `content` to `file`, commits it, and returns the commit.
        fn commit(&self, file: &str, content: &str, title: &str) -> String {
            std::fs::write(self.directory.path().join(file), content).expect("the file is written");
            self.git(&["add", "--all"]);
            self.git(&["commit", "--quiet", "--message", title]);
            self.git(&["rev-parse", "HEAD"])
        }
    }

    fn clone_in(directory: &TempDir) -> BareClone {
        BareClone::open(directory.path().join("widgets.git"), []).expect("a bare clone")
    }

    fn branch(name: &str, local: Option<&str>) -> FetchRef {
        FetchRef {
            remote: format!("refs/heads/{name}"),
            local: local.map(str::to_owned),
        }
    }

    #[test]
    fn a_clone_is_made_once_and_opened_after_that() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        let first = remote.commit("one.txt", "one\n", "first");
        let clone = clone_in(&directory);
        clone
            .fetch(
                &remote.address(),
                &[branch("main", Some("refs/komrade/main"))],
            )
            .expect("fetched");

        let again = clone_in(&directory);

        assert_eq!(
            again.commit("refs/komrade/main").expect("asked"),
            Some(first)
        );
    }

    #[test]
    fn a_fetch_brings_the_commits_of_a_ref_and_keeps_them_under_the_ref_it_names() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        let first = remote.commit("one.txt", "one\n", "first");
        remote.git(&["switch", "--quiet", "--create", "feature"]);
        let second = remote.commit("two.txt", "two\n", "second");
        let clone = clone_in(&directory);

        clone
            .fetch(
                &remote.address(),
                &[
                    branch("main", Some("refs/komrade/bases/main")),
                    branch("feature", None),
                ],
            )
            .expect("fetched");

        assert_eq!(
            clone.commit("refs/komrade/bases/main").expect("asked"),
            Some(first.clone())
        );
        // The commit of the other ref is there, and under no ref until it is kept.
        assert_eq!(clone.commit(&second).expect("asked"), Some(second.clone()));
        clone.keep(&second, "refs/komrade/heads/one").expect("kept");
        assert_eq!(
            clone.commit("refs/komrade/heads/one").expect("asked"),
            Some(second.clone())
        );
        assert_eq!(
            clone.merge_base(&second, &first).expect("asked"),
            Some(first)
        );
    }

    #[test]
    fn a_ref_that_the_remote_lacks_is_not_found_and_an_address_that_is_none_is_unreachable() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        remote.commit("one.txt", "one\n", "first");
        let clone = clone_in(&directory);

        let missing = clone
            .fetch(
                &remote.address(),
                &[branch("main", None), branch("gone", None)],
            )
            .expect_err("no such ref");
        let nowhere = directory.path().join("nowhere").display().to_string();
        let unreachable = clone
            .fetch(&nowhere, &[branch("main", None)])
            .expect_err("no such address");

        assert_eq!(
            *missing,
            FetchError::RefNotFound {
                address: remote.address(),
                reference: "refs/heads/gone".to_owned()
            }
        );
        assert_eq!(*unreachable, FetchError::Unreachable { address: nowhere });
    }

    #[test]
    fn an_address_or_a_ref_that_git_would_read_as_something_else_is_not_fetched() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        remote.commit("one.txt", "one\n", "first");
        let clone = clone_in(&directory);

        let option = clone
            .fetch("--upload-pack=true", &[branch("main", None)])
            .expect_err("an option");
        let refspec = FetchRef {
            remote: "main".to_owned(),
            local: None,
        };
        let short = clone
            .fetch(&remote.address(), &[refspec])
            .expect_err("no ref in full");

        assert!(matches!(*option, FetchError::Unreachable { .. }));
        assert!(matches!(*short, FetchError::Unreachable { .. }));
    }

    #[test]
    fn the_commits_and_the_diff_between_two_commits_are_read() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        let greeting = |greeting: &str| format!("one\ntwo\nthree\n{greeting}\nfive\nsix\n");
        let base = remote.commit("greeting.txt", &greeting("hello"), "first");
        let second = remote.commit(
            "greeting.txt",
            &greeting("good morning"),
            "say good morning",
        );
        remote.git(&["mv", "greeting.txt", "morning.txt"]);
        let third = remote.commit("new.txt", "new\n", "move the greeting");
        let clone = clone_in(&directory);
        clone
            .fetch(&remote.address(), &[branch("main", None)])
            .expect("fetched");

        let commits = clone.commits_between(&base, &third).expect("read");
        let diff = clone.diff(&base, &third).expect("read");

        assert_eq!(
            commits,
            [
                CommitInfo {
                    id: second,
                    title: "say good morning".to_owned(),
                    author: "Ada".to_owned(),
                    authored_at: 1_795_857_242,
                },
                CommitInfo {
                    id: third.clone(),
                    title: "move the greeting".to_owned(),
                    author: "Ada".to_owned(),
                    authored_at: 1_795_857_242,
                },
            ]
        );
        assert!(
            diff.starts_with("diff --git a/greeting.txt b/morning.txt\n"),
            "{diff}"
        );
        assert!(
            diff.contains("\nrename from greeting.txt\nrename to morning.txt\n"),
            "{diff}"
        );
        assert!(diff.contains("\n-hello\n+good morning\n"), "{diff}");
        assert!(
            diff.contains("\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\n"),
            "{diff}"
        );
        assert_eq!(clone.commits_between(&third, &third).expect("read"), []);
        assert_eq!(clone.diff(&third, &third).expect("read"), "");
    }

    #[test]
    fn a_commit_that_the_clone_lacks_is_none_and_reading_it_fails() {
        let directory = tempfile::tempdir().expect("a directory");
        let clone = clone_in(&directory);
        let absent = "4be1c07".repeat(5) + "00000";

        assert_eq!(clone.commit(&absent).expect("asked"), None);
        assert_eq!(
            clone.commit("refs/komrade/heads/none").expect("asked"),
            None
        );
        let error = clone.diff(&absent, &absent).expect_err("no such commit");
        assert_eq!(
            *error,
            BareCloneError::Failed {
                path: clone.path().to_owned()
            }
        );
    }

    #[test]
    fn two_histories_that_share_nothing_have_no_merge_base() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        let first = remote.commit("one.txt", "one\n", "first");
        remote.git(&["switch", "--quiet", "--orphan", "elsewhere"]);
        let other = remote.commit("two.txt", "two\n", "another start");
        let clone = clone_in(&directory);
        clone
            .fetch(
                &remote.address(),
                &[branch("main", None), branch("elsewhere", None)],
            )
            .expect("fetched");

        assert_eq!(clone.merge_base(&first, &other).expect("asked"), None);
    }
}
