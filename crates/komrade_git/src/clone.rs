//! A bare clone that komrade keeps for itself, as a contract: it starts empty, and holds what was fetched into it.
//!
//! Review reads every diff in such a clone, so it never reads a working tree and writes into no clone of the user.
//! A [`GitBackend`](crate::GitBackend) opens one, and [`GitClone`] is the handle to it: the backend is the
//! factory, as `PtyBackend` is the factory of a `Pty`.

use std::fmt::Debug;
use std::path::PathBuf;
use std::time::Duration;

/// A bare clone on disk, which komrade alone writes: the handle that a
/// [`GitBackend`](crate::GitBackend) opens.
///
/// It has no remote and no branch of its own: each [fetch](Self::fetch) names the address it fetches from and the
/// refs it wants, and what is to stay is [kept](Self::keep) under a ref until it is [let go](Self::let_go).
/// Nothing collects its garbage, so a commit that was fetched stays readable, also after that.
/// Opening one writes nothing: the clone is made on disk when something is first fetched into it.
pub trait GitClone: Debug {
    /// Fetches `refs` from the repository at `address`, with every commit they reach and no tag.
    ///
    /// It asks for nothing, neither in a terminal nor in a window: an address that wants a password that the access of the
    /// clone does not give is not fetched from.
    /// It ends within `limit`, also when the other side is silent. What it started then may still run for a while, and
    /// brings nothing any more.
    ///
    /// # Errors
    ///
    /// [`FetchError::NotConfigured`] when the clone is to use komrade's own access and there is none,
    /// [`FetchError::Unreachable`] when the address does not answer, or does not let the clone read the repository,
    /// [`FetchError::NoLogin`] when it wants a login over HTTP that there is not,
    /// [`FetchError::RefNotFound`] when it answers and lacks one of the refs,
    /// [`FetchError::TookTooLong`] when it did not send everything within `limit`,
    /// and [`FetchError::Failed`] when the clone could not be made, or could not take what was sent.
    fn fetch(
        &self,
        address: &str,
        refs: &[FetchRef],
        limit: Duration,
    ) -> exn::Result<(), FetchError>;

    /// Keeps `commit` under `reference`, a ref of the clone in full, so the commit and its history stay.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when the clone lacks the commit, or the ref could not be written.
    fn keep(&self, commit: &str, reference: &str) -> exn::Result<(), GitCloneError>;

    /// The name of each ref of the clone below `prefix`, which ends with a `/`, in full and in the order of their names.
    /// None when nothing was ever fetched into the clone.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when the clone could not be read.
    fn refs_below(&self, prefix: &str) -> exn::Result<Vec<String>, GitCloneError>;

    /// Removes `reference`, a ref of the clone in full, so nothing keeps its commit any more. It is no error when the clone
    /// has none of that name.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when the clone could not be read, or the ref could not be removed.
    fn let_go(&self, reference: &str) -> exn::Result<(), GitCloneError>;

    /// The commit that `revision` names in the clone: a ref in full, or the hash of a commit. `None` when the clone
    /// has none of that name, and when nothing was ever fetched into it.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when the clone could not be read.
    fn commit(&self, revision: &str) -> exn::Result<Option<String>, GitCloneError>;

    /// The best common ancestor of two commits: where the history of `one` left the history of `other`.
    /// `None` when they share no history.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when the clone lacks one of them, or could not be read.
    fn merge_base(&self, one: &str, other: &str) -> exn::Result<Option<String>, GitCloneError>;

    /// The commits that `head` has and `base` has not, the oldest first.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when the clone lacks one of the two, or could not be read.
    fn commits_between(
        &self,
        base: &str,
        head: &str,
    ) -> exn::Result<Vec<CommitInfo>, GitCloneError>;

    /// What changes from `base` to `head`, as one patch in the unified format, as `git diff` writes one, with a
    /// file that moved as one file. No configuration of the user changes how it looks.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when the clone lacks one of the two, or could not be read.
    fn diff(&self, base: &str, head: &str) -> exn::Result<String, GitCloneError>;

    /// The same patch, or `None` once it has more than `most_bytes`: it is not worked out any further then.
    ///
    /// # Errors
    ///
    /// As those of [`diff`](Self::diff).
    fn diff_up_to(
        &self,
        base: &str,
        head: &str,
        most_bytes: usize,
    ) -> exn::Result<Option<String>, GitCloneError>;

    /// What is at `path` in the tree of `commit`, or `None` when no file is. `path` is written as git writes it, with
    /// `/` between its parts. It is looked up in the tree alone and never on the disk, and no link in it is followed.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when the clone lacks the commit, or could not be read.
    fn file(
        &self,
        commit: &str,
        path: &str,
        most_bytes: u64,
    ) -> exn::Result<Option<GitFile>, GitCloneError>;
}

/// What the tree of a commit holds at the path of a file. Its `Debug` says only how long a content is.
#[derive(Clone, PartialEq, Eq)]
pub enum GitFile {
    Content(Vec<u8>),
    /// It has more bytes than were asked for, and was not read.
    TooLarge {
        bytes: u64,
    },
    /// A symbolic link, with what it points at as it is written.
    SymbolicLink(Vec<u8>),
    /// Another repository, at this commit.
    Submodule {
        commit: String,
    },
}

impl Debug for GitFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Content(content) => write!(f, "Content({} bytes)", content.len()),
            Self::TooLarge { bytes } => write!(f, "TooLarge({bytes} bytes)"),
            Self::SymbolicLink(target) => {
                write!(f, "SymbolicLink({:?})", String::from_utf8_lossy(target))
            }
            Self::Submodule { commit } => write!(f, "Submodule({commit})"),
        }
    }
}

/// How a fetch gets in to the repository it fetches from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Access {
    /// As the user's own git does: with the git configuration of the user as it is, its credential helpers, its
    /// rewritten URLs and its ssh. komrade adds only that none of them asks for anything, and that ssh ends.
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

/// What the files of a bare clone say of it, when all of them are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloneCondition {
    /// Nothing was fetched into it, or its disk is away.
    NotThere,
    Whole,
    /// Every file could be read, and their bytes are wrong: it does not get better by itself.
    Spoiled {
        reason: String,
    },
    /// A fetch of the same backend took too long, and still writes in it. So nothing was read.
    StillFetched,
    /// Not every file could be read, as when a right is missing, the disk fails or too many files are open, or the path
    /// holds something else.
    NotKnown {
        reason: String,
    },
}

/// Why a bare clone could not be opened, read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GitCloneError {
    /// What was asked could not be done in the clone: the path holds something else than a clone, the clone
    /// lacks a commit that was named, or it could not be read or written.
    #[error("the bare clone at `{path}` could not be read or written")]
    Failed { path: PathBuf },
}

/// Why a fetch brought nothing into a bare clone.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// The address did not answer: there is no network, it names no repository, or it does not let the clone read it
    /// and did not say that it wants a login.
    #[error("`{address}` cannot be reached")]
    Unreachable { address: String },
    /// The address answered over HTTP that it wants a login, and there is none, or it does not take the one that there
    /// is. Some forges say so of a repository that they do not have, too.
    #[error("`{address}` wants a login, and there is none that it takes")]
    NoLogin { address: String },
    /// The remote answered, and has no such ref.
    #[error("`{address}` has no ref `{reference}`")]
    RefNotFound { address: String, reference: String },
    /// The remote did not send everything in the time that the fetch had.
    #[error("`{address}` did not send everything within {limit:?}")]
    TookTooLong { address: String, limit: Duration },
    /// The clone is to get in with what komrade holds for itself, and komrade holds nothing.
    #[error("komrade has no access of its own to `{address}`")]
    NotConfigured { address: String },
    /// The clone could not be made, or the remote answered and what it sent could not be written into the clone.
    #[error("the fetch into the bare clone at `{path}` failed")]
    Failed { path: PathBuf },
}
