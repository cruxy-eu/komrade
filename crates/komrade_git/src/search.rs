//! Which directories on disk are checkouts and bare clones.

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

/// Every checkout and bare clone in `root`, itself among them.
///
/// It looks into no hidden directory, into no checkout and through no symbolic link. What it cannot read has none.
pub fn checkouts_in(root: &Path) -> Vec<FoundCheckout> {
    let mut found = Vec::new();
    let mut to_search = vec![root.to_path_buf()];
    while let Some(path) = to_search.pop() {
        let (kind, look_into) = match kind_of(&path) {
            Kind::Checkout => (Some(CheckoutKind::Checkout), false),
            Kind::Bare => (Some(CheckoutKind::Bare), false),
            Kind::AroundClone => (Some(CheckoutKind::Bare), true),
            Kind::Plain => (None, true),
        };
        if look_into {
            to_search.extend(visible_directories(&path));
        }
        if let Some(kind) = kind {
            found.push(FoundCheckout { path, kind });
        }
    }
    found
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

fn kind_of(directory: &Path) -> Kind {
    let git = directory.join(".git");
    if git.is_dir() {
        return Kind::Checkout;
    }
    if let Ok(text) = std::fs::read_to_string(&git) {
        let named = text.trim().trim_start_matches("gitdir:").trim();
        let within = directory
            .join(named)
            .canonicalize()
            .is_ok_and(|git_directory| git_directory.starts_with(directory));
        return if within {
            Kind::AroundClone
        } else {
            Kind::Checkout
        };
    }
    let bare = directory.join("HEAD").is_file()
        && directory.join("objects").is_dir()
        && directory.join("refs").is_dir();
    if bare { Kind::Bare } else { Kind::Plain }
}

/// The directories in `directory` whose names do not start with a dot.
fn visible_directories(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .collect()
}
