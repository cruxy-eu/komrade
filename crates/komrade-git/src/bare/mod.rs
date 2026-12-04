//! A bare clone that komrade keeps for itself: it starts empty, and holds what was fetched into it.
//!
//! Review reads every diff in such a clone, so it never reads a working tree and writes into no clone of the user.
//! Everything here is done with gitoxide, in this process: making the clone, fetching into it, keeping a commit
//! under a ref, finding a merge base, walking commits, and writing a diff as a patch.
//! This module starts no `git` command.
//! gitoxide itself starts the programs that a transport is made of, as git does: `ssh` for an address over ssh,
//! `git-upload-pack` for a repository on this machine, and the credential helpers that the configuration names.

mod patch;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use exn::{OptionExt, ResultExt};
use gix::bstr::ByteSlice;
use gix::refs::transaction::PreviousValue;
use gix::remote::Direction;
use gix::revision::walk::Sorting;
use gix::traverse::commit::simple::CommitTimeOrder;

/// A bare clone on disk, which komrade alone writes.
///
/// It has no remote and no branch of its own: each [fetch](Self::fetch) names the address it fetches from and the
/// refs it wants, and what is to stay is [kept](Self::keep) under a ref.
/// Nothing collects its garbage, so a commit that was fetched stays readable.
#[derive(Debug, Clone)]
pub struct BareClone {
    path: PathBuf,
    access: Access,
}

/// How a fetch gets in to the repository it fetches from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Access {
    /// As the user's own git does: with the git configuration of the user as it is, its credential helpers, its
    /// rewritten URLs and its ssh. komrade adds nothing to it, and asks nobody for a password.
    #[default]
    User,
    /// With what komrade holds for itself, and with nothing of the user's: no configuration but the clone's own.
    Own(OwnAccess),
}

/// What komrade holds for itself to get in to a forge.
#[derive(Clone, PartialEq, Eq)]
pub enum OwnAccess {
    /// Nothing: komrade was told to use its own access, and was given none. Every fetch is refused, and says so.
    NotConfigured,
    /// A token that the forge handed out, for an address over HTTPS.
    Token { token: String },
    /// A private key, for an address over ssh, and the hosts that komrade knows.
    /// No other key, no agent, and no ssh configuration of the user is used, and a host that is not among the
    /// known ones is not spoken to.
    SshKey { key: PathBuf, known_hosts: PathBuf },
}

/// The name that a token is the password of: forges take a token under it, whoever the token belongs to.
const TOKEN_USERNAME: &str = "x-access-token";

/// Writes what kind of access it is, and never the token.
impl std::fmt::Debug for OwnAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured => f.write_str("NotConfigured"),
            Self::Token { .. } => f.debug_struct("Token").finish_non_exhaustive(),
            Self::SshKey { key, known_hosts } => f
                .debug_struct("SshKey")
                .field("key", key)
                .field("known_hosts", known_hosts)
                .finish(),
        }
    }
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

/// One commit, as its repository tells of it.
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
    /// What was asked could not be done in the clone: it lacks a commit that was named, or it could not be read
    /// or written.
    #[error("the bare clone at `{path}` could not be read or written")]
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
    /// The clone is to get in with what komrade holds for itself, and komrade holds nothing.
    #[error("komrade has no access of its own to `{address}`")]
    NotConfigured { address: String },
    /// The remote answered, and what it sent could not be written into the clone.
    #[error("the fetch into the bare clone at `{path}` failed")]
    Failed { path: PathBuf },
}

/// What gitoxide said when it failed: the cause below an error of this module.
#[derive(Debug, thiserror::Error)]
#[error("{report}")]
struct Gitoxide {
    report: String,
}

/// What gitoxide said, as a cause. Its errors are of many types, and each writes what went wrong.
fn said(error: impl std::fmt::Debug) -> Gitoxide {
    Gitoxide {
        report: format!("{error:?}"),
    }
}

/// The settings that every opening of a clone has: gitoxide never asks on a terminal for what it lacks.
const NEVER_ASK: &str = "gitoxide.credentials.terminalPrompt=false";

impl BareClone {
    /// Opens the bare clone at `path`, and makes an empty one there when there is none.
    /// A fetch into it gets in as `access` says.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::NotMade`] when there is no clone and none could be made.
    pub fn open(path: impl Into<PathBuf>, access: Access) -> exn::Result<Self, BareCloneError> {
        let clone = Self {
            path: path.into(),
            access,
        };
        if clone.path.join("HEAD").is_file() {
            return Ok(clone);
        }
        let not_made = || BareCloneError::NotMade {
            path: clone.path.clone(),
        };
        std::fs::create_dir_all(&clone.path).or_raise(not_made)?;
        // Nobody's configuration has a say in how the clone is made.
        gix::ThreadSafeRepository::init_opts(
            &clone.path,
            gix::create::Kind::Bare,
            gix::create::Options::default(),
            gix::open::Options::isolated(),
        )
        .map_err(said)
        .or_raise(not_made)?;
        Ok(clone)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Fetches `refs` from the repository at `address`, with every commit they reach and no tag.
    ///
    /// It never asks for a password: an address that wants one that the access of the clone does not give is
    /// unreachable.
    ///
    /// # Errors
    ///
    /// [`FetchError::NotConfigured`] when the clone is to use komrade's own access and there is none,
    /// [`FetchError::Unreachable`] when the address does not answer,
    /// [`FetchError::RefNotFound`] when it answers and lacks one of the refs,
    /// and [`FetchError::Failed`] when the clone could not take what it sent.
    pub fn fetch(&self, address: &str, refs: &[FetchRef]) -> exn::Result<(), FetchError> {
        let unreachable = || FetchError::Unreachable {
            address: address.to_owned(),
        };
        let failed = || FetchError::Failed {
            path: self.path.clone(),
        };
        let token = match &self.access {
            Access::Own(OwnAccess::NotConfigured) => exn::bail!(FetchError::NotConfigured {
                address: address.to_owned()
            }),
            Access::Own(OwnAccess::Token { token }) => Some(token.clone()),
            Access::User | Access::Own(OwnAccess::SshKey { .. }) => None,
        };
        // An address that starts with a dash would be read as an option by the program that a transport starts.
        if address.starts_with('-') || refs.iter().any(|reference| !is_full_ref(reference)) {
            exn::bail!(unreachable());
        }
        let repo = gix::open_opts(&self.path, self.fetch_options())
            .map_err(said)
            .or_raise(failed)?;
        let refspecs = refs.iter().map(|reference| match &reference.local {
            Some(local) => format!("+{}:{local}", reference.remote),
            None => reference.remote.clone(),
        });
        let refspecs: Vec<String> = refspecs.collect();
        let remote = repo
            .remote_at(address)
            .map_err(said)
            .or_raise(unreachable)?
            .with_fetch_tags(gix::remote::fetch::Tags::None)
            .with_refspecs(refspecs.iter().map(String::as_str), Direction::Fetch)
            .map_err(said)
            .or_raise(failed)?;
        let connection = remote
            .connect(Direction::Fetch)
            .map_err(said)
            .or_raise(unreachable)?;
        let connection = connection.with_credentials(move |action| match (&token, action) {
            (Some(token), gix::credentials::helper::Action::Get(context)) => {
                Ok(Some(gix::credentials::protocol::Outcome {
                    identity: gix::sec::identity::Account {
                        username: TOKEN_USERNAME.to_owned(),
                        password: token.clone(),
                        oauth_refresh_token: None,
                    },
                    next: context.into(),
                }))
            }
            // Nothing is stored and nothing is forgotten: the token is komrade's own to hold.
            (Some(_), _) => Ok(None),
            (None, action) => gix::credentials::builtin(action),
        });
        let prepared = connection
            .prepare_fetch(gix::progress::Discard, Default::default())
            .map_err(said)
            .or_raise(unreachable)?;
        let mappings = &prepared.ref_map().mappings;
        let missing = refs.iter().find(|reference| {
            let wanted = reference.remote.as_bytes().as_bstr();
            !mappings
                .iter()
                .any(|mapping| mapping.remote.as_name() == Some(wanted))
        });
        if let Some(missing) = missing {
            exn::bail!(FetchError::RefNotFound {
                address: address.to_owned(),
                reference: missing.remote.clone(),
            });
        }
        prepared
            .receive(gix::progress::Discard, &AtomicBool::new(false))
            .map_err(said)
            .or_raise(failed)?;
        Ok(())
    }

    /// Keeps `commit` under `reference`, a ref of the clone in full, so the commit and its history stay.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::Failed`] when the clone lacks the commit, or the ref could not be written.
    pub fn keep(&self, commit: &str, reference: &str) -> exn::Result<(), BareCloneError> {
        let failed = || self.failed();
        let repo = self.reading()?;
        let id = self.held(&repo, commit)?.ok_or_raise(failed)?;
        repo.reference(reference, id, PreviousValue::Any, "komrade: keep a head")
            .map_err(said)
            .or_raise(failed)?;
        Ok(())
    }

    /// The commit that `revision` names in the clone: a ref in full, or the hash of a commit. `None` when the clone
    /// has none of that name.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::Failed`] when the clone could not be read.
    pub fn commit(&self, revision: &str) -> exn::Result<Option<String>, BareCloneError> {
        let repo = self.reading()?;
        Ok(self.held(&repo, revision)?.map(|id| id.to_string()))
    }

    /// The best common ancestor of two commits: where the history of `one` left the history of `other`.
    /// `None` when they share no history.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::Failed`] when the clone lacks one of them, or could not be read.
    pub fn merge_base(
        &self,
        one: &str,
        other: &str,
    ) -> exn::Result<Option<String>, BareCloneError> {
        let failed = || self.failed();
        let repo = self.reading()?;
        let one = self.held(&repo, one)?.ok_or_raise(failed)?;
        let other = self.held(&repo, other)?.ok_or_raise(failed)?;
        let base = repo.merge_base(one, other).map_err(said).or_raise(failed)?;
        Ok(base.map(|base| base.to_string()))
    }

    /// The commits that `head` has and `base` has not, the oldest first.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::Failed`] when the clone lacks one of the two, or could not be read.
    pub fn commits_between(
        &self,
        base: &str,
        head: &str,
    ) -> exn::Result<Vec<CommitInfo>, BareCloneError> {
        let failed = || self.failed();
        let repo = self.reading()?;
        let base = self.held(&repo, base)?.ok_or_raise(failed)?;
        let head = self.held(&repo, head)?.ok_or_raise(failed)?;
        let walk = repo
            .rev_walk([head])
            .with_hidden([base])
            .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
            .all()
            .map_err(said)
            .or_raise(failed)?;
        let mut commits = Vec::new();
        for info in walk {
            let info = info.map_err(said).or_raise(failed)?;
            let commit = info.object().map_err(said).or_raise(failed)?;
            let author = commit.author().map_err(said).or_raise(failed)?;
            let authored_at = author.time().map_err(said).or_raise(failed)?.seconds;
            commits.push(CommitInfo {
                id: info.id.to_string(),
                title: commit
                    .message()
                    .map_err(said)
                    .or_raise(failed)?
                    .summary()
                    .to_str_lossy()
                    .into_owned(),
                author: author.name.to_str_lossy().into_owned(),
                authored_at,
            });
        }
        commits.reverse();
        Ok(commits)
    }

    /// What changes from `base` to `head`, as one patch in the unified format, as `git diff` writes one, with a
    /// file that moved as one file. No configuration of the user changes how it looks.
    ///
    /// # Errors
    ///
    /// [`BareCloneError::Failed`] when the clone lacks one of the two, or could not be read.
    pub fn diff(&self, base: &str, head: &str) -> exn::Result<String, BareCloneError> {
        let failed = || self.failed();
        let repo = self.reading()?;
        let tree = |commit: &str| {
            let id = self.held(&repo, commit)?.ok_or_raise(failed)?;
            let commit = repo.find_commit(id).map_err(said).or_raise(failed)?;
            commit.tree().map_err(said).or_raise(failed)
        };
        let (old, new) = (tree(base)?, tree(head)?);
        patch::between(&repo, &old, &new).or_raise(failed)
    }

    fn failed(&self) -> BareCloneError {
        BareCloneError::Failed {
            path: self.path.clone(),
        }
    }

    /// The clone, opened to read and to write refs: with its own configuration and no other, so what is read is
    /// the same whoever runs komrade.
    fn reading(&self) -> exn::Result<gix::Repository, BareCloneError> {
        gix::open_opts(&self.path, gix::open::Options::isolated())
            .map_err(said)
            .or_raise(|| self.failed())
    }

    /// How the clone is opened to fetch: with the configuration of the user, or with none but its own and what
    /// komrade holds.
    fn fetch_options(&self) -> gix::open::Options {
        match &self.access {
            Access::User => gix::open::Options::default().config_overrides([NEVER_ASK]),
            Access::Own(OwnAccess::SshKey { key, known_hosts }) => {
                let ssh = format!(
                    "core.sshCommand=ssh -F /dev/null -i {} -o IdentitiesOnly=yes -o IdentityAgent=none \
                     -o BatchMode=yes -o UserKnownHostsFile={} -o StrictHostKeyChecking=yes",
                    key.display(),
                    known_hosts.display()
                );
                gix::open::Options::isolated().config_overrides([
                    NEVER_ASK.to_owned(),
                    "ssh.variant=ssh".to_owned(),
                    ssh,
                ])
            }
            Access::Own(OwnAccess::NotConfigured | OwnAccess::Token { .. }) => {
                gix::open::Options::isolated().config_overrides([NEVER_ASK])
            }
        }
    }

    /// The commit that `revision` names, when the clone holds it: a ref in full, or the hash of a commit.
    fn held(
        &self,
        repo: &gix::Repository,
        revision: &str,
    ) -> exn::Result<Option<gix::ObjectId>, BareCloneError> {
        let failed = || self.failed();
        let id = if revision.starts_with("refs/") {
            let Some(mut reference) = repo
                .try_find_reference(revision)
                .map_err(said)
                .or_raise(failed)?
            else {
                return Ok(None);
            };
            reference
                .peel_to_id()
                .map_err(said)
                .or_raise(failed)?
                .detach()
        } else {
            match gix::ObjectId::from_hex(revision.as_bytes()) {
                Ok(id) => id,
                Err(_) => return Ok(None),
            }
        };
        let header = repo.try_find_header(id).map_err(said).or_raise(failed)?;
        Ok(header
            .is_some_and(|header| header.kind() == gix::object::Kind::Commit)
            .then_some(id))
    }
}

/// Whether both names of a ref to fetch are refs in full, which nothing reads as anything else.
fn is_full_ref(reference: &FetchRef) -> bool {
    let full = |name: &str| name.starts_with("refs/") && !name.contains([':', ' ', '+', '*']);
    full(&reference.remote) && reference.local.as_deref().is_none_or(full)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use tempfile::TempDir;

    use super::*;

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).trim().to_owned()
    }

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

        /// What a git command writes, as it writes it.
        fn git_exactly(&self, arguments: &[&str]) -> String {
            let output = Command::new("git")
                .arg("-C")
                .arg(self.directory.path())
                .args(arguments)
                .output()
                .expect("git runs");
            assert!(output.status.success(), "git {arguments:?}");
            String::from_utf8_lossy(&output.stdout).into_owned()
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
        BareClone::open(directory.path().join("widgets.git"), Access::User).expect("a bare clone")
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
    fn a_clone_that_is_to_use_komrade_s_own_access_fetches_with_it_and_not_at_all_without_one() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        let first = remote.commit("one.txt", "one\n", "first");
        let path = directory.path().join("widgets.git");
        let main = [branch("main", Some("refs/komrade/main"))];

        let unconfigured = BareClone::open(&path, Access::Own(OwnAccess::NotConfigured))
            .expect("a bare clone")
            .fetch(&remote.address(), &main)
            .expect_err("no access");
        assert_eq!(
            *unconfigured,
            FetchError::NotConfigured {
                address: remote.address()
            }
        );

        // A repository on this machine asks for no token, and the clone reads no configuration but its own.
        let token = OwnAccess::Token {
            token: "a-secret".to_owned(),
        };
        assert!(!format!("{token:?}").contains("a-secret"));
        let own = BareClone::open(&path, Access::Own(token)).expect("a bare clone");
        own.fetch(&remote.address(), &main).expect("fetched");
        assert_eq!(own.commit("refs/komrade/main").expect("asked"), Some(first));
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

    /// A patch without what gitoxide leaves out of it: the function that git names after the header of a hunk.
    fn without_sections(patch: &str) -> String {
        let plain = |line: &str| match line.strip_prefix("@@ ") {
            Some(ranges) => {
                let ranges = ranges.split(" @@").next().unwrap_or(ranges);
                format!("@@ {ranges} @@\n")
            }
            None => format!("{line}\n"),
        };
        patch.lines().map(plain).collect()
    }

    #[test]
    fn a_diff_is_the_patch_that_git_writes_for_every_kind_of_change() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        let numbered = |lines: std::ops::RangeInclusive<u32>| -> String {
            lines.map(|line| format!("line {line}\n")).collect()
        };
        std::fs::create_dir(remote.directory.path().join("src")).expect("a directory");
        std::fs::write(remote.directory.path().join("gone.txt"), "to go\n").expect("written");
        std::fs::write(remote.directory.path().join("picture.bin"), [0, 1, 2, 0]).expect("written");
        std::fs::write(remote.directory.path().join("run.sh"), "echo run\n").expect("written");
        std::fs::write(
            remote.directory.path().join("src/long.txt"),
            numbered(1..=40),
        )
        .expect("written");
        std::fs::write(
            remote.directory.path().join("moved from.txt"),
            numbered(1..=12),
        )
        .expect("written");
        let base = remote.commit("unended.txt", "one\ntwo", "first");

        std::fs::remove_file(remote.directory.path().join("gone.txt")).expect("removed");
        std::fs::write(remote.directory.path().join("picture.bin"), [0, 3, 2, 0]).expect("written");
        let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(remote.directory.path().join("run.sh"), executable)
            .expect("made executable");
        let long = numbered(1..=40)
            .replace("line 3\n", "line three\n")
            .replace("line 30\n", "line 30\nline 30 and a half\n");
        std::fs::write(remote.directory.path().join("src/long.txt"), long).expect("written");
        remote.git(&["mv", "moved from.txt", "moved to.txt"]);
        let moved = numbered(1..=12).replace("line 12\n", "line twelve\n");
        std::fs::write(remote.directory.path().join("moved to.txt"), moved).expect("written");
        std::fs::write(remote.directory.path().join("new.txt"), "new\n").expect("written");
        std::fs::write(remote.directory.path().join("empty.txt"), "").expect("written");
        let head = remote.commit("unended.txt", "one\ntwo\nthree", "second");
        let clone = clone_in(&directory);
        clone
            .fetch(&remote.address(), &[branch("main", None)])
            .expect("fetched");

        let ours = clone.diff(&base, &head).expect("read");

        let theirs = remote.git_exactly(&[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--find-renames",
            "--unified=3",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            &base,
            &head,
        ]);
        assert_eq!(ours, without_sections(&theirs));
        for expected in [
            "deleted file mode 100644",
            "old mode 100644\nnew mode 100755",
            "rename from moved from.txt\nrename to moved to.txt",
            "--- a/moved from.txt\t\n+++ b/moved to.txt\t",
            "Binary files a/picture.bin and b/picture.bin differ",
            "\\ No newline at end of file",
            "diff --git a/empty.txt b/empty.txt\nnew file mode 100644\nindex 0000000..e69de29\n",
        ] {
            assert!(ours.contains(expected), "{expected}: {ours}");
        }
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
