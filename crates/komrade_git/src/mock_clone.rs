//! The bare clones of [`MockGitBackend`](crate::MockGitBackend): what they hold is in memory, and nothing is
//! fetched from anywhere.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::mock::locked;
use crate::{
    Access, CommitInfo, FetchError, FetchRef, GitClone, GitCloneError, GitFile, OwnAccess,
};

/// One fetch that a mock clone made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockFetch {
    /// The clone that fetched.
    pub path: PathBuf,
    pub address: String,
    pub refs: Vec<FetchRef>,
}

/// What the clones of one mock backend share: what it was told, and what each clone holds.
#[derive(Debug, Default)]
pub(crate) struct MockClones {
    /// The refs of each repository to fetch from, by its address, each with the commit it is at.
    pub(crate) remotes: HashMap<String, HashMap<String, String>>,
    /// Two commits, and the commit at which their histories meet.
    pub(crate) merge_bases: Vec<(String, String, String)>,
    /// The commits and the patch from one commit to another.
    pub(crate) diffs: HashMap<(String, String), (Vec<CommitInfo>, String)>,
    /// What each commit has at a path.
    pub(crate) files: HashMap<(String, String), GitFile>,
    pub(crate) fetches: Vec<MockFetch>,
    held: HashMap<PathBuf, Held>,
}

/// What one clone holds.
#[derive(Debug, Default)]
struct Held {
    commits: HashSet<String>,
    refs: HashMap<String, String>,
}

impl MockClones {
    pub(crate) fn holds(&self, path: &Path) -> bool {
        self.held.contains_key(path)
    }

    pub(crate) fn put_aside(&mut self, path: &Path) -> PathBuf {
        let aside = path.with_extension("spoiled");
        if let Some(held) = self.held.remove(path) {
            self.held.insert(aside.clone(), held);
        }
        aside
    }

    fn merge_base(&self, one: &str, other: &str) -> Option<&str> {
        self.merge_bases.iter().find_map(|(a, b, base)| {
            ((a == one && b == other) || (a == other && b == one)).then_some(base.as_str())
        })
    }

    /// The commit that `revision` names in the clone at `path`: a ref in full, or a commit.
    /// A clone that holds two commits holds where their histories meet.
    fn commit(&self, path: &PathBuf, revision: &str) -> Option<String> {
        let held = self.held.get(path)?;
        if let Some(commit) = held.refs.get(revision) {
            return Some(commit.clone());
        }
        let ancestor = self.merge_bases.iter().any(|(one, other, base)| {
            base == revision && held.commits.contains(one) && held.commits.contains(other)
        });
        (held.commits.contains(revision) || ancestor).then(|| revision.to_owned())
    }
}

/// A bare clone of [`MockGitBackend`](crate::MockGitBackend).
///
/// A fetch brings the commit of each ref that the backend was told the remote has, and is written down.
/// Two handles to one path are the same clone.
#[derive(Debug, Clone)]
pub struct MockGitClone {
    path: PathBuf,
    access: Access,
    clones: Arc<Mutex<MockClones>>,
}

impl MockGitClone {
    pub(crate) fn new(path: PathBuf, access: Access, clones: Arc<Mutex<MockClones>>) -> Self {
        Self {
            path,
            access,
            clones,
        }
    }

    fn failed(&self) -> GitCloneError {
        GitCloneError::Failed {
            path: self.path.clone(),
        }
    }
}

impl GitClone for MockGitClone {
    fn fetch(
        &self,
        address: &str,
        refs: &[FetchRef],
        _limit: Duration,
    ) -> exn::Result<(), FetchError> {
        if self.access == Access::Own(OwnAccess::NotConfigured) {
            exn::bail!(FetchError::NotConfigured {
                address: address.to_owned()
            });
        }
        let mut clones = locked(&self.clones);
        clones.fetches.push(MockFetch {
            path: self.path.clone(),
            address: address.to_owned(),
            refs: refs.to_vec(),
        });
        let Some(remote) = clones.remotes.get(address).cloned() else {
            exn::bail!(FetchError::Unreachable {
                address: address.to_owned()
            });
        };
        if let Some(missing) = refs
            .iter()
            .find(|wanted| !remote.contains_key(&wanted.remote))
        {
            exn::bail!(FetchError::RefNotFound {
                address: address.to_owned(),
                reference: missing.remote.clone(),
            });
        }
        let held = clones.held.entry(self.path.clone()).or_default();
        for wanted in refs {
            let commit = &remote[&wanted.remote];
            held.commits.insert(commit.clone());
            if let Some(local) = &wanted.local {
                held.refs.insert(local.clone(), commit.clone());
            }
        }
        Ok(())
    }

    fn keep(&self, commit: &str, reference: &str) -> exn::Result<(), GitCloneError> {
        let mut clones = locked(&self.clones);
        let Some(commit) = clones.commit(&self.path, commit) else {
            exn::bail!(self.failed());
        };
        let held = clones.held.entry(self.path.clone()).or_default();
        held.refs.insert(reference.to_owned(), commit);
        Ok(())
    }

    fn refs_below(&self, prefix: &str) -> exn::Result<Vec<String>, GitCloneError> {
        let clones = locked(&self.clones);
        let refs = clones.held.get(&self.path).map(|held| held.refs.keys());
        let below = refs
            .into_iter()
            .flatten()
            .filter(|it| it.starts_with(prefix));
        let mut below: Vec<String> = below.cloned().collect();
        below.sort();
        Ok(below)
    }

    fn let_go(&self, reference: &str) -> exn::Result<(), GitCloneError> {
        if let Some(held) = locked(&self.clones).held.get_mut(&self.path) {
            held.refs.remove(reference);
        }
        Ok(())
    }

    fn commit(&self, revision: &str) -> exn::Result<Option<String>, GitCloneError> {
        Ok(locked(&self.clones).commit(&self.path, revision))
    }

    fn merge_base(&self, one: &str, other: &str) -> exn::Result<Option<String>, GitCloneError> {
        let clones = locked(&self.clones);
        for end in [one, other] {
            if clones.commit(&self.path, end).is_none() {
                exn::bail!(self.failed());
            }
        }
        Ok(clones.merge_base(one, other).map(str::to_owned))
    }

    fn commits_between(
        &self,
        base: &str,
        head: &str,
    ) -> exn::Result<Vec<CommitInfo>, GitCloneError> {
        let clones = locked(&self.clones);
        match clones.diffs.get(&(base.to_owned(), head.to_owned())) {
            Some((commits, _)) => Ok(commits.clone()),
            None => exn::bail!(self.failed()),
        }
    }

    fn diff(&self, base: &str, head: &str) -> exn::Result<String, GitCloneError> {
        let clones = locked(&self.clones);
        match clones.diffs.get(&(base.to_owned(), head.to_owned())) {
            Some((_, patch)) => Ok(patch.clone()),
            None => exn::bail!(self.failed()),
        }
    }

    fn diff_up_to(
        &self,
        base: &str,
        head: &str,
        most_bytes: usize,
    ) -> exn::Result<Option<String>, GitCloneError> {
        let patch = self.diff(base, head)?;
        Ok((patch.len() <= most_bytes).then_some(patch))
    }

    fn file(
        &self,
        commit: &str,
        path: &str,
        most_bytes: u64,
    ) -> exn::Result<Option<GitFile>, GitCloneError> {
        let clones = locked(&self.clones);
        if clones.commit(&self.path, commit).is_none() {
            exn::bail!(self.failed());
        }
        let file = clones.files.get(&(commit.to_owned(), path.to_owned()));
        Ok(file.map(|file| match file {
            GitFile::Content(content) if content.len() as u64 > most_bytes => GitFile::TooLarge {
                bytes: content.len() as u64,
            },
            file => file.clone(),
        }))
    }
}
