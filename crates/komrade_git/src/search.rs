//! Which directories on disk are checkouts and bare clones.

use std::collections::BTreeMap;
use std::fs::Metadata;
use std::io::{ErrorKind, Result};
use std::path::{Path, PathBuf};

/// A directory that git keeps something in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FoundCheckout {
    pub path: PathBuf,
    pub kind: CheckoutKind,
}

/// What git keeps in a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckoutKind {
    /// The files of a branch: a clone with its `.git` directory in it, or a linked worktree.
    Checkout,
    /// A clone with no files: a bare one, or the directory around one that is hidden in it, as `.bare` with a `.git`
    /// file that names it.
    Bare,
}

/// What a search of a directory found, and where it could not look.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchedDirectory {
    pub checkouts: Vec<FoundCheckout>,
    /// Each directory that could not be read, or not whole, with why: what else is in it is not known.
    pub unreadable: BTreeMap<PathBuf, String>,
}

/// Every checkout and bare clone in `root`, itself among them.
///
/// It looks into no hidden directory, into no checkout and through no symbolic link. A `root` that is not there is
/// one that cannot be read: its disk may be gone.
pub fn checkouts_in(root: &Path) -> SearchedDirectory {
    let mut found = SearchedDirectory::default();
    let mut to_search = vec![root.to_path_buf()];
    while let Some(path) = to_search.pop() {
        match look_at(&path, &mut to_search) {
            Ok(Some(kind)) => found.checkouts.push(FoundCheckout { path, kind }),
            Ok(None) => {}
            // It went since the directory above it was read.
            Err(error) if error.kind() == ErrorKind::NotFound && path != root => {}
            Err(error) => {
                found.unreadable.insert(path, error.to_string());
            }
        }
    }
    found
}

/// What git keeps in the directory at `path`, whose own directories go to `to_search` when it is one to look into.
fn look_at(path: &Path, to_search: &mut Vec<PathBuf>) -> Result<Option<CheckoutKind>> {
    let (kind, look_into) = match kind_of(path)? {
        Kind::Checkout => (Some(CheckoutKind::Checkout), false),
        Kind::Bare => (Some(CheckoutKind::Bare), false),
        Kind::AroundClone => (Some(CheckoutKind::Bare), true),
        Kind::Plain => (None, true),
    };
    if look_into {
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() && !entry.file_name().to_string_lossy().starts_with('.')
            {
                to_search.push(entry.path());
            }
        }
    }
    Ok(kind)
}

/// What a directory is to the search.
#[derive(Debug, PartialEq, Eq)]
enum Kind {
    /// It holds the files of a branch, and nothing to look for.
    Checkout,
    /// A bare clone, with nothing to look for in it.
    Bare,
    /// A directory that has a clone hidden in it and its worktrees next to that: a clone, and a directory to look
    /// into.
    AroundClone,
    /// Any other directory, to look into.
    Plain,
}

fn kind_of(directory: &Path) -> Result<Kind> {
    let git = directory.join(".git");
    let there = match git.metadata() {
        Ok(there) => Some(there),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    if there.as_ref().is_some_and(Metadata::is_dir) {
        return Ok(Kind::Checkout);
    }
    if there.is_some() {
        let text = std::fs::read_to_string(&git)?;
        let named = text.trim().trim_start_matches("gitdir:").trim();
        let within = directory
            .join(named)
            .canonicalize()
            .is_ok_and(|git_directory| git_directory.starts_with(directory));
        return Ok(if within {
            Kind::AroundClone
        } else {
            Kind::Checkout
        });
    }
    let bare = directory.join("HEAD").is_file()
        && directory.join("objects").is_dir()
        && directory.join("refs").is_dir();
    Ok(if bare { Kind::Bare } else { Kind::Plain })
}

#[cfg(test)]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn a_directory_that_cannot_be_read_is_told_apart_from_one_with_nothing_in_it() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let root = tmp.path();
        let (empty, closed) = (root.join("empty"), root.join("closed"));
        fs::create_dir_all(root.join("api/.git")).expect("a checkout");
        fs::create_dir(&empty).expect("a directory");
        fs::create_dir(&closed).expect("a directory");
        fs::set_permissions(&closed, Permissions::from_mode(0o000)).expect("closed");
        // Whoever may read everything can read this one too.
        let is_closed = fs::read_dir(&closed).is_err();

        let found = checkouts_in(root);
        let gone = checkouts_in(&root.join("gone"));
        fs::set_permissions(&closed, Permissions::from_mode(0o700)).expect("open again");

        assert_eq!(
            found.checkouts,
            [FoundCheckout {
                path: root.join("api"),
                kind: CheckoutKind::Checkout,
            }]
        );
        assert_eq!(found.unreadable.contains_key(&closed), is_closed);
        assert!(!found.unreadable.contains_key(&empty));
        assert_eq!(gone.checkouts, []);
        assert!(gone.unreadable.contains_key(&root.join("gone")));
        assert_eq!(checkouts_in(&empty), SearchedDirectory::default());
    }
}
