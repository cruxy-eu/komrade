//! Which branches a clone has checked out, wherever its worktrees are: git checks out none of them once more.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use komrade_git::GitError;
use komrade_git::command::output_in_git_directory;
use komrade_kernel::BranchName;

/// Each branch that is checked out in the clone with the git directory `common`, or in a worktree of it, with where
/// that is. Git also counts a worktree whose directory is gone, and so does this.
pub(crate) fn checked_out_in(common: &Path) -> Result<BTreeMap<BranchName, PathBuf>, GitError> {
    let listed = output_in_git_directory(common, &["worktree", "list", "--porcelain", "-z"])?;
    let mut checked_out = BTreeMap::new();
    let mut worktree = None;
    for line in listed.split(|byte| *byte == 0) {
        if let Some(path) = line.strip_prefix(b"worktree ") {
            worktree = Some(PathBuf::from(OsStr::from_bytes(path)));
        } else if let Some(branch) = line.strip_prefix(b"branch refs/heads/")
            && let Ok(branch) = BranchName::new(&String::from_utf8_lossy(branch))
            && let Some(path) = worktree.take()
        {
            checked_out.insert(branch, path);
        }
    }
    Ok(checked_out)
}
