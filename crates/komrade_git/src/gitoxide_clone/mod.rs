//! A bare clone on gitoxide: the [`GitClone`] that [`GitoxideBackend`](crate::GitoxideBackend) opens.
//!
//! Everything here is done with gitoxide, in this process: making the clone, fetching into it, keeping a commit
//! under a ref, finding a merge base, walking commits, and writing a diff as a patch.
//! The one `git` command that is started is `git credential`, for the credentials of the user.
//! gitoxide itself starts the programs that a transport is made of, as git does: `ssh` for an address over ssh, and
//! `git-upload-pack` for a repository on this machine.

mod condition;
mod fetching;
mod patch;
mod unattended;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use exn::{OptionExt, ResultExt};
use gix::bstr::ByteSlice;
use gix::objs::tree::EntryKind;
use gix::protocol::transport::client::blocking_io::connect;
use gix::refs::transaction::PreviousValue;
use gix::remote::Direction;
use gix::revision::walk::Sorting;
use gix::traverse::commit::simple::CommitTimeOrder;

pub(crate) use fetching::Fetching;

use crate::clone::{
    Access, CloneCondition, CommitInfo, FetchError, FetchRef, GitClone, GitCloneError, GitFile,
    OwnAccess,
};
use unattended::Login;

/// A bare clone on disk, through gitoxide. See [`GitClone`] for what it does.
#[derive(Debug, Clone)]
pub struct GitoxideClone {
    path: PathBuf,
    access: Access,
    /// What the other clones of its backend know too.
    fetching: Fetching,
}

/// What gitoxide said when it failed: the cause below an error of this module.
#[derive(Debug, thiserror::Error)]
#[error("{report}")]
pub(crate) struct Gitoxide {
    report: String,
}

/// What gitoxide said, as a cause. Its errors are of many types, and each writes what went wrong.
pub(crate) fn said(error: impl std::fmt::Debug) -> Gitoxide {
    Gitoxide {
        report: format!("{error:?}"),
    }
}

/// The settings that every opening of a clone has: gitoxide never asks on a terminal for what it lacks.
const NEVER_ASK: &str = "gitoxide.credentials.terminalPrompt=false";

impl GitoxideClone {
    /// The clone at `path`, into which a fetch gets in as `access` says. Nothing is written: the clone is made
    /// when something is first fetched into it.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when the path holds something else than a clone, which komrade must not
    /// write over.
    pub(crate) fn open(
        path: &Path,
        access: Access,
        fetching: Fetching,
    ) -> exn::Result<Self, GitCloneError> {
        let clone = Self {
            path: path.to_owned(),
            access,
            fetching,
        };
        let something_else = match std::fs::read_dir(path) {
            Ok(mut entries) => !clone.is_made() && entries.next().is_some(),
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        };
        if something_else {
            exn::bail!(clone.failed());
        }
        Ok(clone)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the clone is on disk: something was fetched into it before.
    fn is_made(&self) -> bool {
        self.path.join("HEAD").is_file()
    }

    /// Makes the clone on disk when it is not there, with no configuration but its own: nobody's configuration
    /// has a say in how it is made.
    fn make(&self) -> exn::Result<(), FetchError> {
        if self.is_made() {
            return Ok(());
        }
        let failed = || FetchError::Failed {
            path: self.path.clone(),
        };
        std::fs::create_dir_all(&self.path).or_raise(failed)?;
        gix::ThreadSafeRepository::init_opts(
            &self.path,
            gix::create::Kind::Bare,
            gix::create::Options::default(),
            gix::open::Options::isolated(),
        )
        .map_err(said)
        .or_raise(failed)?;
        Ok(())
    }

    fn failed(&self) -> GitCloneError {
        GitCloneError::Failed {
            path: self.path.clone(),
        }
    }

    /// The clone, opened to read and to write refs: with its own configuration and no other, so what is read is
    /// the same whoever runs komrade.
    fn reading(&self) -> exn::Result<gix::Repository, GitCloneError> {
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
                     -o UserKnownHostsFile={} -o StrictHostKeyChecking=yes",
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
    ) -> exn::Result<Option<gix::ObjectId>, GitCloneError> {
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

    /// Fetches as [`fetch`](GitClone::fetch) says, until `given_up` says that nobody waits for it any more.
    fn fetch_until(
        &self,
        address: &str,
        refs: &[FetchRef],
        given_up: &AtomicBool,
    ) -> exn::Result<(), FetchError> {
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
        self.make()?;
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
        let (url, version) = remote
            .sanitized_url_and_version(Direction::Fetch)
            .map_err(said)
            .or_raise(unreachable)?;
        let login = Login::new(token, &url.scheme);
        let ssh = repo.ssh_connect_options().map_err(said).or_raise(failed)?;
        let options = connect::Options {
            version,
            ssh: unattended::ssh(ssh),
            trace: false,
        };
        let transport = connect::connect(url, options)
            .map_err(said)
            .or_raise(unreachable)?;
        let connection = remote.to_connection_with_transport(transport);
        let connection = connection.with_credentials(|action| login.answer(action));
        let prepared = connection
            .prepare_fetch(gix::progress::Discard, Default::default())
            .map_err(said)
            .or_raise(|| match login.is_missing() {
                true => FetchError::NoLogin {
                    address: address.to_owned(),
                },
                false => unreachable(),
            })?;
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
        // Without a commit to bring, `receive` looks at nothing before it sets the refs.
        if given_up.load(Ordering::Relaxed) {
            exn::bail!(failed());
        }
        prepared
            .receive(gix::progress::Discard, given_up)
            .map_err(said)
            .or_raise(failed)?;
        Ok(())
    }
}

/// What the files of the clone at `path` say of it.
pub(crate) fn condition_of(path: &Path, fetching: &Fetching) -> CloneCondition {
    if fetching.is_into(path) {
        return CloneCondition::StillFetched;
    }
    condition::condition(path)
}

/// Renames the clone at `path` to the first of `<name>.spoiled`, `<name>.spoiled-2` and so on that is free.
pub(crate) fn put_aside(path: &Path) -> exn::Result<PathBuf, GitCloneError> {
    let failed = || GitCloneError::Failed {
        path: path.to_owned(),
    };
    let names = std::iter::once("spoiled".to_owned());
    let names = names.chain((2_u32..).map(|which| format!("spoiled-{which}")));
    for name in names {
        let aside = path.with_extension(name);
        match std::fs::symlink_metadata(&aside) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::rename(path, &aside).or_raise(failed)?;
                return Ok(aside);
            }
            Err(error) => return Err(error).or_raise(failed),
        }
    }
    exn::bail!(failed())
}

impl GitClone for GitoxideClone {
    fn fetch(
        &self,
        address: &str,
        refs: &[FetchRef],
        limit: Duration,
    ) -> exn::Result<(), FetchError> {
        let failed = || FetchError::Failed {
            path: self.path.clone(),
        };
        let given_up = Arc::new(AtomicBool::new(false));
        let (send, fetched) = mpsc::channel();
        // A read that waits for the other side cannot be interrupted, so it waits on a thread of its own.
        let fetch = {
            let (clone, given_up) = (self.clone(), Arc::clone(&given_up));
            let (address, refs) = (address.to_owned(), refs.to_vec());
            let writes = self.fetching.begin(&self.path);
            move || {
                let fetched = clone.fetch_until(&address, &refs, &given_up);
                // Whoever hears that it failed may look at the clone at once.
                drop(writes);
                // When it took too long nobody waits for it any more.
                let _ = send.send(fetched);
            }
        };
        std::thread::Builder::new()
            .name("fetch".to_owned())
            .spawn(fetch)
            .or_raise(failed)?;
        match fetched.recv_timeout(limit) {
            Ok(fetched) => fetched,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                given_up.store(true, Ordering::Relaxed);
                exn::bail!(FetchError::TookTooLong {
                    address: address.to_owned(),
                    limit,
                })
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => exn::bail!(failed()),
        }
    }

    fn keep(&self, commit: &str, reference: &str) -> exn::Result<(), GitCloneError> {
        let failed = || self.failed();
        let repo = self.reading()?;
        let id = self.held(&repo, commit)?.ok_or_raise(failed)?;
        repo.reference(reference, id, PreviousValue::Any, "komrade: keep a head")
            .map_err(said)
            .or_raise(failed)?;
        Ok(())
    }

    fn refs_below(&self, prefix: &str) -> exn::Result<Vec<String>, GitCloneError> {
        if !self.is_made() {
            return Ok(Vec::new());
        }
        let failed = || self.failed();
        let repo = self.reading()?;
        let refs = repo.references().map_err(said).or_raise(failed)?;
        let below = refs.prefixed(prefix).map_err(said).or_raise(failed)?;
        let names = below.map(|reference| {
            let reference = reference.map_err(said).or_raise(failed)?;
            Ok(reference.name().as_bstr().to_string())
        });
        let mut names = names.collect::<exn::Result<Vec<_>, _>>()?;
        names.sort();
        Ok(names)
    }

    fn let_go(&self, reference: &str) -> exn::Result<(), GitCloneError> {
        if !self.is_made() {
            return Ok(());
        }
        let failed = || self.failed();
        let repo = self.reading()?;
        let found = repo.try_find_reference(reference);
        if let Some(found) = found.map_err(said).or_raise(failed)? {
            found.delete().map_err(said).or_raise(failed)?;
        }
        Ok(())
    }

    fn commit(&self, revision: &str) -> exn::Result<Option<String>, GitCloneError> {
        if !self.is_made() {
            return Ok(None);
        }
        let repo = self.reading()?;
        Ok(self.held(&repo, revision)?.map(|id| id.to_string()))
    }

    fn merge_base(&self, one: &str, other: &str) -> exn::Result<Option<String>, GitCloneError> {
        let failed = || self.failed();
        let repo = self.reading()?;
        let one = self.held(&repo, one)?.ok_or_raise(failed)?;
        let other = self.held(&repo, other)?.ok_or_raise(failed)?;
        let base = repo.merge_base(one, other).map_err(said).or_raise(failed)?;
        Ok(base.map(|base| base.to_string()))
    }

    fn commits_between(
        &self,
        base: &str,
        head: &str,
    ) -> exn::Result<Vec<CommitInfo>, GitCloneError> {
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

    fn diff(&self, base: &str, head: &str) -> exn::Result<String, GitCloneError> {
        let patch = self.diff_up_to(base, head, usize::MAX)?;
        patch.ok_or_raise(|| self.failed())
    }

    fn diff_up_to(
        &self,
        base: &str,
        head: &str,
        most_bytes: usize,
    ) -> exn::Result<Option<String>, GitCloneError> {
        let failed = || self.failed();
        let repo = self.reading()?;
        let tree = |commit: &str| {
            let id = self.held(&repo, commit)?.ok_or_raise(failed)?;
            let commit = repo.find_commit(id).map_err(said).or_raise(failed)?;
            commit.tree().map_err(said).or_raise(failed)
        };
        let (old, new) = (tree(base)?, tree(head)?);
        patch::between(&repo, &old, &new, most_bytes).or_raise(failed)
    }

    fn file(
        &self,
        commit: &str,
        path: &str,
        most_bytes: u64,
    ) -> exn::Result<Option<GitFile>, GitCloneError> {
        let failed = || self.failed();
        let repo = self.reading()?;
        let id = self.held(&repo, commit)?.ok_or_raise(failed)?;
        let commit = repo.find_commit(id).map_err(said).or_raise(failed)?;
        let mut tree = commit.tree().map_err(said).or_raise(failed)?;
        let mut parts: Vec<&str> = path.split('/').collect();
        let name = parts.pop().unwrap_or_default();
        for directory in parts {
            let entry = tree.find_entry(directory);
            let Some(entry) = entry.filter(|entry| entry.mode().is_tree()) else {
                return Ok(None);
            };
            let id = entry.object_id();
            tree = repo.find_tree(id).map_err(said).or_raise(failed)?;
        }
        let Some((kind, id)) = tree
            .find_entry(name)
            .map(|entry| (entry.mode().kind(), entry.object_id()))
        else {
            return Ok(None);
        };
        match kind {
            EntryKind::Tree => return Ok(None),
            EntryKind::Commit => {
                return Ok(Some(GitFile::Submodule {
                    commit: id.to_string(),
                }));
            }
            EntryKind::Blob | EntryKind::BlobExecutable | EntryKind::Link => {}
        }
        let bytes = repo.find_header(id).map_err(said).or_raise(failed)?.size();
        if bytes > most_bytes {
            return Ok(Some(GitFile::TooLarge { bytes }));
        }
        let mut blob = repo.find_blob(id).map_err(said).or_raise(failed)?;
        let content = blob.take_data();
        Ok(Some(match kind {
            EntryKind::Link => GitFile::SymbolicLink(content),
            _ => GitFile::Content(content),
        }))
    }
}

/// Whether both names of a ref to fetch are refs in full, which nothing reads as anything else.
fn is_full_ref(reference: &FetchRef) -> bool {
    let full = |name: &str| name.starts_with("refs/") && !name.contains([':', ' ', '+', '*']);
    full(&reference.remote) && reference.local.as_deref().is_none_or(full)
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::process::Command;

    use tempfile::TempDir;

    use super::*;
    use crate::test_program::write_program;
    use crate::{GitBackend, GitoxideBackend};

    /// Far more than a fetch from a repository on this machine takes.
    const LIMIT: Duration = Duration::from_secs(60);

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
                    "-c",
                    "core.autocrlf=false",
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

    fn open(path: &Path, access: Access) -> GitoxideClone {
        GitoxideBackend::without_repository()
            .open_clone(path, access)
            .expect("a bare clone")
    }

    fn clone_in(directory: &TempDir) -> GitoxideClone {
        open(&directory.path().join("widgets.git"), Access::User)
    }

    fn branch(name: &str, local: Option<&str>) -> FetchRef {
        FetchRef {
            remote: format!("refs/heads/{name}"),
            local: local.map(str::to_owned),
        }
    }

    #[test]
    fn a_clone_is_made_by_its_first_fetch_and_opened_after_that() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        let first = remote.commit("one.txt", "one\n", "first");
        let clone = clone_in(&directory);
        assert_eq!(clone.commit("refs/komrade/main").expect("asked"), None);
        assert!(!clone.path().exists(), "opening a clone writes nothing");
        clone
            .fetch(
                &remote.address(),
                &[branch("main", Some("refs/komrade/main"))],
                LIMIT,
            )
            .expect("fetched");

        let again = clone_in(&directory);

        assert_eq!(
            again.commit("refs/komrade/main").expect("asked"),
            Some(first)
        );
    }

    #[test]
    fn a_path_that_holds_something_else_is_not_opened_as_a_clone() {
        let directory = tempfile::tempdir().expect("a directory");
        let path = directory.path().join("widgets.git");
        std::fs::create_dir_all(&path).expect("a directory");
        std::fs::write(path.join("notes.txt"), "mine\n").expect("a file");

        let refused = GitoxideBackend::without_repository()
            .open_clone(&path, Access::User)
            .expect_err("something else is there");

        assert_eq!(*refused, GitCloneError::Failed { path });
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
                LIMIT,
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
    fn what_was_kept_is_listed_until_it_is_let_go_and_its_commit_can_be_read_after_that() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        let commit = remote.commit("one.txt", "one\n", "first");
        let clone = clone_in(&directory);
        let refs_of =
            |clone: &GitoxideClone| clone.refs_below("refs/komrade/heads/").expect("read");
        assert_eq!(refs_of(&clone), [] as [&str; 0]);
        clone
            .let_go("refs/komrade/heads/one")
            .expect("nothing to do");
        clone
            .fetch(
                &remote.address(),
                &[branch("main", Some("refs/komrade/bases/main"))],
                LIMIT,
            )
            .expect("fetched");

        for name in ["refs/komrade/heads/two", "refs/komrade/heads/one"] {
            clone.keep(&commit, name).expect("kept");
        }
        assert_eq!(
            refs_of(&clone),
            ["refs/komrade/heads/one", "refs/komrade/heads/two"]
        );

        clone.let_go("refs/komrade/heads/one").expect("let go");
        clone
            .let_go("refs/komrade/heads/one")
            .expect("it is no error");
        assert_eq!(refs_of(&clone), ["refs/komrade/heads/two"]);
        assert_eq!(clone.commit(&commit).expect("asked"), Some(commit.clone()));
        assert!(
            clone
                .commit("refs/komrade/bases/main")
                .expect("asked")
                .is_some()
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
                LIMIT,
            )
            .expect_err("no such ref");
        let nowhere = directory.path().join("nowhere").display().to_string();
        let unreachable = clone
            .fetch(&nowhere, &[branch("main", None)], LIMIT)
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

        let unconfigured = open(&path, Access::Own(OwnAccess::NotConfigured))
            .fetch(&remote.address(), &main, LIMIT)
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
        let own = open(&path, Access::Own(token));
        own.fetch(&remote.address(), &main, LIMIT).expect("fetched");
        assert_eq!(own.commit("refs/komrade/main").expect("asked"), Some(first));
    }

    #[test]
    fn a_fetch_from_an_address_that_says_nothing_ends_at_its_limit() {
        let directory = tempfile::tempdir().expect("a directory");
        // It takes every connection, and never answers.
        let silent = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = silent.local_addr().expect("an address").port();
        let address = format!("http://127.0.0.1:{port}/widgets.git");
        let limit = Duration::from_millis(100);

        let failed = clone_in(&directory)
            .fetch(&address, &[branch("main", None)], limit)
            .expect_err("nothing was sent");

        assert_eq!(*failed, FetchError::TookTooLong { address, limit });
    }

    /// The address of a repository on a server that answers each request with `status`.
    fn served_with(status: &'static str) -> String {
        let server = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = server.local_addr().expect("an address").port();
        std::thread::spawn(move || {
            for connection in server.incoming() {
                let mut connection = connection.expect("a connection");
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    if connection.read(&mut byte).unwrap_or(0) == 0 {
                        break;
                    }
                    request.extend(byte);
                }
                let login = "WWW-Authenticate: Basic realm=\"a forge\"";
                let answer = format!(
                    "HTTP/1.1 {status}\r\n{login}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = connection.write_all(answer.as_bytes());
            }
        });
        format!("http://127.0.0.1:{port}/widgets.git")
    }

    #[test]
    fn a_login_that_is_not_there_is_told_from_an_address_that_is_unreachable() {
        let directory = tempfile::tempdir().expect("a directory");
        let fetched = |address: &str| {
            clone_in(&directory)
                .fetch(address, &[branch("main", None)], LIMIT)
                .map_err(|error| (*error).clone())
        };

        let address = served_with("401 Unauthorized");
        assert_eq!(fetched(&address), Err(FetchError::NoLogin { address }));
        for status in ["403 Forbidden", "404 Not Found", "500 Broken"] {
            let address = served_with(status);
            let failed = fetched(&address);
            assert_eq!(failed, Err(FetchError::Unreachable { address }), "{status}");
        }
    }

    #[test]
    fn a_fetch_that_was_given_up_sets_no_ref_also_when_there_is_no_commit_to_bring() {
        let remote = Remote::new();
        remote.commit("one.txt", "one\n", "the first");
        let directory = tempfile::tempdir().expect("a directory");
        let clone = clone_in(&directory);
        let into = |local| [branch("main", Some(local))];
        clone
            .fetch(&remote.address(), &into("refs/komrade/main"), LIMIT)
            .expect("fetched");

        let late = into("refs/komrade/late");
        let given_up = AtomicBool::new(true);
        clone
            .fetch_until(&remote.address(), &late, &given_up)
            .expect_err("it was given up");

        assert_eq!(clone.commit("refs/komrade/late").expect("asked"), None);
    }

    #[test]
    fn the_ssh_of_the_user_is_started_with_what_makes_it_end_and_ask_nothing() {
        let directory = tempfile::tempdir().expect("a directory");
        let told = directory.path().join("told");
        let ssh = directory.path().join("ssh");
        let script = format!("#!/bin/sh\necho \"$@\" > '{}'\nexit 1\n", told.display());
        write_program(&ssh, &script);
        let clone = clone_in(&directory);
        clone.make().expect("a clone");
        // The configuration of the clone counts as that of the user does.
        let configured = format!("[core]\nsshCommand = {} -i mine\n", ssh.display());
        let mut configuration = OpenOptions::new()
            .append(true)
            .open(clone.path().join("config"))
            .expect("the configuration");
        configuration
            .write_all(configured.as_bytes())
            .expect("it is written");

        let failed = clone
            .fetch(
                "git@example.com:acme/widgets.git",
                &[branch("main", None)],
                LIMIT,
            )
            .expect_err("nobody answers");

        assert!(
            matches!(*failed, FetchError::Unreachable { .. }),
            "{failed:?}"
        );
        let told = std::fs::read_to_string(told).expect("ssh was started");
        assert!(told.starts_with("-i mine -o BatchMode=yes"), "{told}");
        assert!(told.contains("-o ServerAliveInterval=15"), "{told}");
        assert!(told.contains("git@example.com"), "{told}");
    }

    #[test]
    fn an_address_or_a_ref_that_git_would_read_as_something_else_is_not_fetched() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        remote.commit("one.txt", "one\n", "first");
        let clone = clone_in(&directory);

        let option = clone
            .fetch("--upload-pack=true", &[branch("main", None)], LIMIT)
            .expect_err("an option");
        let refspec = FetchRef {
            remote: "main".to_owned(),
            local: None,
        };
        let short = clone
            .fetch(&remote.address(), &[refspec], LIMIT)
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
            .fetch(&remote.address(), &[branch("main", None)], LIMIT)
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
        let up_to = |most| clone.diff_up_to(&base, &third, most).expect("read");
        assert_eq!(up_to(diff.len()), Some(diff.clone()));
        assert_eq!(up_to(diff.len() - 1), None);
    }

    #[test]
    fn a_file_is_read_as_a_commit_has_it_and_a_path_leads_nowhere_else() {
        let directory = tempfile::tempdir().expect("a directory");
        let remote = Remote::new();
        let here = remote.directory.path();
        std::fs::create_dir(here.join("src")).expect("a directory");
        std::fs::write(here.join("src/lib.rs"), "one\r\ntwo").expect("written");
        std::fs::write(here.join("latin.txt"), b"caf\xe9\n").expect("written");
        std::os::unix::fs::symlink("../../secret", here.join("link")).expect("linked");
        std::os::unix::fs::symlink("src", here.join("to_src")).expect("linked");
        let first = remote.commit("gone.txt", "to go\n", "first");
        let submodule = format!("160000,{first},vendor");
        remote.git(&["rm", "--quiet", "gone.txt"]);
        remote.git(&["update-index", "--add", "--cacheinfo", &submodule]);
        remote.git(&["commit", "--quiet", "--message", "second"]);
        let head = remote.git(&["rev-parse", "HEAD"]);
        let clone = clone_in(&directory);
        clone
            .fetch(&remote.address(), &[branch("main", None)], LIMIT)
            .expect("fetched");
        let read = |commit: &str, path: &str| clone.file(commit, path, 8).expect("read");

        let content = |text: &[u8]| Some(GitFile::Content(text.to_vec()));
        assert_eq!(read(&head, "src/lib.rs"), content(b"one\r\ntwo"));
        assert_eq!(read(&head, "latin.txt"), content(b"caf\xe9\n"));
        assert_eq!(read(&first, "gone.txt"), content(b"to go\n"));
        assert_eq!(
            clone.file(&head, "src/lib.rs", 7).expect("read"),
            Some(GitFile::TooLarge { bytes: 8 })
        );
        assert_eq!(
            clone.file(&head, "link", 100).expect("read"),
            Some(GitFile::SymbolicLink(b"../../secret".to_vec()))
        );
        assert_eq!(
            read(&head, "vendor"),
            Some(GitFile::Submodule {
                commit: first.clone()
            })
        );
        let absolute = here.join("latin.txt").display().to_string();
        for nowhere in [
            "gone.txt",
            "src",
            "src/",
            "",
            "/",
            "/latin.txt",
            "src//lib.rs",
            "src/../latin.txt",
            "./latin.txt",
            "../latin.txt",
            "latin.txt/more",
            "to_src/lib.rs",
            "vendor/gone.txt",
            &absolute,
        ] {
            assert_eq!(read(&head, nowhere), None, "{nowhere}");
        }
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
            .fetch(&remote.address(), &[branch("main", None)], LIMIT)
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
            GitCloneError::Failed {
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
                LIMIT,
            )
            .expect("fetched");

        assert_eq!(clone.merge_base(&first, &other).expect("asked"), None);
    }
}
