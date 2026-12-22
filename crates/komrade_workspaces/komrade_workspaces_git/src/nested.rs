//! The git repositories in what a worktree ignores: git says nothing of them, and they would go with the worktree.
//!
//! It asks git for the ignored directories, each once and not for what is in it, and lists only those, by the names
//! and the kinds that a directory holds: it opens no file and asks for the size or the time of none.

use std::ffi::OsStr;
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::cut_off::{entries, submodules_in, succeeded};
use crate::link_to;

/// The first repository found in the ignored directories of the checkout at `path`, or of a submodule in it: a clone,
/// a worktree or a bare repository.
pub(crate) fn repository_in(path: &Path) -> Result<Option<PathBuf>> {
    let ignored = list(
        path,
        &["--others", "--ignored", "--exclude-standard", "--directory"],
    )?;
    let directories = entries(&ignored).filter(|entry| entry.ends_with(b"/"));
    for directory in directories {
        let found = first_below(path.join(OsStr::from_bytes(directory)))?;
        if found.is_some() {
            return Ok(found);
        }
    }
    for (_, submodule) in submodules_in(&list(path, &["--stage"])?) {
        let submodule = path.join(submodule);
        if link_to(&submodule, path).is_none() && submodule.join(".git").exists() {
            let found = repository_in(&submodule)?;
            if found.is_some() {
                return Ok(found);
            }
        }
    }
    Ok(None)
}

fn list(path: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["ls-files", "-z"])
        .args(args)
        .output()?;
    succeeded(output)
}

/// The first repository in `directory`, itself among them. It follows no symbolic link.
fn first_below(directory: PathBuf) -> Result<Option<PathBuf>> {
    let mut to_search = vec![directory];
    while let Some(directory) = to_search.pop() {
        let listed = match fs::read_dir(&directory) {
            Ok(listed) => listed,
            // A build may be at work there.
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => {
                let reason = format!("`{}` could not be searched: {error}", directory.display());
                return Err(Error::other(reason));
            }
        };
        let mut of_a_bare_one = 0;
        for entry in listed {
            let entry = entry?;
            let name = entry.file_name();
            if name == ".git" {
                return Ok(Some(directory));
            }
            of_a_bare_one += usize::from(name == "HEAD" || name == "objects" || name == "refs");
            if entry.file_type()?.is_dir() {
                to_search.push(entry.path());
            }
        }
        if of_a_bare_one == 3 {
            return Ok(Some(directory));
        }
    }
    Ok(None)
}
