//! Shared git command execution utilities.

use crate::{CommitsAt, GitError, HeadCommit, UnpushedCommits};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::{ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use tempfile::NamedTempFile;

/// Run a git command at a specific path and return the output.
pub fn run_git_at(path: &Path, args: &[&str]) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(["-C", &path.display().to_string()])
        .args(args)
        .output()
        .map_err(|e| GitError::CommandError(e.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(GitError::CommandError(stderr.to_string()));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// What git writes for `args` in the repository at `path` itself. When none is there it fails, and does not go on to the
/// one that `path` is in.
pub fn output_in(path: &Path, args: &[&str]) -> Result<Vec<u8>, GitError> {
    let output = Command::new("git")
        .env("GIT_CEILING_DIRECTORIES", path.parent().unwrap_or(path))
        .arg("-C")
        .arg(path)
        .args(args)
        .output()
        .map_err(|e| GitError::CommandError(e.to_string()))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(GitError::CommandError(reason))
    }
}

/// The subset of `paths` that git ignores in the worktree at `worktree_path`.
pub fn ignored(worktree_path: &Path, paths: &[PathBuf]) -> Result<Vec<PathBuf>, GitError> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut child = Command::new("git")
        .args(["-C", &worktree_path.display().to_string()])
        .args(["check-ignore", "-z", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| GitError::CommandError(e.to_string()))?;
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_os_str().as_encoded_bytes());
        input.push(0);
    }
    child
        .stdin
        .take()
        .ok_or_else(|| GitError::CommandError("git check-ignore has no stdin".to_string()))?
        .write_all(&input)
        .map_err(|e| GitError::CommandError(e.to_string()))?;
    let output = child
        .wait_with_output()
        .map_err(|e| GitError::CommandError(e.to_string()))?;

    // `git check-ignore` exits with 1 when none of the paths is ignored.
    if !matches!(output.status.code(), Some(0 | 1)) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(GitError::CommandError(stderr.to_string()));
    }

    Ok(String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect())
}

/// Check if a worktree has uncommitted changes, as [`uncommitted_changes`] counts them.
pub fn has_uncommitted_changes(worktree_path: &Path) -> Result<bool, GitError> {
    Ok(uncommitted_changes(worktree_path)? > 0)
}

/// The files in the checkout at `path` that are changed or new, and not committed. Everything that asks whether work
/// would be lost asks this, so that a kind of change that git does not show is counted in each of them.
///
/// These count too, though `git status` can be silent about them:
/// - what is in a submodule, as one file, or file by file when git does not name the submodule
/// - a [rebase](changes_in_rebase)
/// - what somebody told git not to look at, with `git update-index --skip-worktree` or `--assume-unchanged`
pub fn uncommitted_changes(path: &Path) -> Result<usize, GitError> {
    // The user may have git say nothing of new files, or of a submodule.
    let status = [
        "status",
        "--porcelain",
        "-z",
        "--untracked-files=normal",
        "--ignore-submodules=none",
    ];
    let status = match index_without_marks(path)? {
        Some(index) => output_over(path, index.path(), &status, &[])?,
        None => output_in(
            path,
            &[&["-c", "core.fsmonitor=false"], &status[..]].concat(),
        )?,
    };
    let changed = changed_in(&status)?;
    let mut changes = changed.len() + changes_in_rebase(path)?;
    let named: BTreeSet<PathBuf> = changed.iter().map(|file| path.join(file)).collect();
    // Git reads the configuration of a submodule there, and it says nothing of a rebase.
    let submodules = checked_out_in(path)?.into_iter();
    for submodule in submodules.filter(|it| !named.contains(it)) {
        changes += uncommitted_changes(&submodule)?;
    }
    Ok(changes)
}

/// The files that `status` names, which git wrote with `--porcelain -z`.
fn changed_in(status: &[u8]) -> Result<Vec<&OsStr>, GitError> {
    let mut changed = Vec::new();
    let mut entries = status
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty());
    while let Some(entry) = entries.next() {
        let [index, worktree, b' ', file @ ..] = entry else {
            return Err(not_understood("status"));
        };
        changed.push(OsStr::from_bytes(file));
        if [index, worktree].iter().any(|it| matches!(it, b'R' | b'C')) {
            // What it was called before.
            entries.next();
        }
    }
    Ok(changed)
}

/// That `git` with `command` wrote an entry that is none. Nobody may take that for nothing to say.
fn not_understood(command: &str) -> GitError {
    GitError::CommandError(format!(
        "`git {command}` wrote something that komrade does not understand"
    ))
}

/// A copy of the index of the checkout at `path` in which git looks at every file that is there, when somebody told it
/// not to look at one of them. The marks in the index itself stay.
///
/// A sparse checkout marks each file that it leaves out in the same way. One that is not there keeps its mark.
fn index_without_marks(path: &Path) -> Result<Option<NamedTempFile>, GitError> {
    let listed = output_in(path, &["ls-files", "-v", "--stage", "-z"])?;
    let mut marked = Vec::new();
    let entries = listed.split(|byte| *byte == 0);
    for entry in entries.filter(|entry| !entry.is_empty()) {
        // Its tag is `S` for the one mark, and in lower case for the other.
        let [tag, b' ', staged @ ..] = entry else {
            return Err(not_understood("ls-files"));
        };
        let file = staged.iter().position(|byte| *byte == b'\t');
        let file = file.and_then(|tab| staged.get(tab + 1..));
        let file = path.join(OsStr::from_bytes(
            file.ok_or_else(|| not_understood("ls-files"))?,
        ));
        let is_marked = *tag == b'S' || tag.is_ascii_lowercase();
        if is_marked && file.symlink_metadata().is_ok() {
            marked.extend_from_slice(staged);
            marked.push(0);
        }
    }
    if marked.is_empty() {
        return Ok(None);
    }
    let copied = || -> std::io::Result<NamedTempFile> {
        let index = git_directory_of(path)
            .map_err(std::io::Error::other)?
            .join("index");
        let copy = NamedTempFile::new()?;
        std::fs::copy(&index, copy.path())?;
        // Git reads a file again that is no older than the index: it may have changed without its time saying so.
        copy.as_file().set_modified(index.metadata()?.modified()?)?;
        Ok(copy)
    };
    let copy = copied().map_err(|error| GitError::CommandError(error.to_string()))?;
    // A new entry has no mark, and no time and size either, so git reads the file itself.
    let enter_anew = ["update-index", "-z", "--index-info"];
    output_over(path, copy.path(), &enter_anew, &marked)?;
    Ok(Some(copy))
}

/// What git writes for `args` in the checkout at `path`, with `index` in place of its own and `input` on its stdin.
fn output_over(
    path: &Path,
    index: &Path,
    args: &[&str],
    input: &[u8],
) -> Result<Vec<u8>, GitError> {
    let failed = |error: std::io::Error| GitError::CommandError(error.to_string());
    let mut child = Command::new("git")
        .env("GIT_CEILING_DIRECTORIES", path.parent().unwrap_or(path))
        .env("GIT_INDEX_FILE", index)
        .arg("-C")
        .arg(path)
        // With `core.ignoreStat`, git marks each entry that it writes as one not to look at.
        .args(["-c", "core.fsmonitor=false", "-c", "core.ignoreStat=false"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let mut stdin = child.stdin.take();
    let written = stdin.as_mut().map_or(Ok(()), |it| it.write_all(input));
    drop(stdin);
    let output = child.wait_with_output().map_err(failed)?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(GitError::CommandError(reason));
    }
    written.map_err(failed)?;
    Ok(output.stdout)
}

/// Where git keeps a rebase in the git directory of its worktree, by the way it goes. `git am` keeps its patches in the
/// second one too, and they go with the worktree just the same.
pub(crate) const REBASES: [&str; 2] = ["rebase-merge", "rebase-apply"];

/// The directory of the rebase that is under way in the worktree at `path`.
fn rebase_in(path: &Path) -> Result<Option<PathBuf>, GitError> {
    let git_directory = git_directory_of(path)?;
    let mut kept = REBASES.iter().map(|way| git_directory.join(way));
    Ok(kept.find(|directory| directory.is_dir()))
}

/// The commit that the file `name` in the directory of a `rebase` names. None when there is no such file.
fn kept_commit(rebase: &Path, name: &str) -> Result<Option<String>, GitError> {
    let file = rebase.join(name);
    match std::fs::read_to_string(&file) {
        Ok(commit) => Ok(Some(commit.trim_end().to_owned())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(GitError::CommandError(format!(
            "`{}`: {error}",
            file.display()
        ))),
    }
}

/// Whether the repository at `path` still has `commit`: git prunes one that nothing names.
fn has_commit(path: &Path, commit: &str) -> Result<bool, GitError> {
    let found = lines_of(path, &["rev-list", "--no-walk", "--ignore-missing", commit])?;
    Ok(found > 0)
}

/// The changes that go with the worktree at `path` because a rebase is under way in it, and that `git status` does not
/// name: the files that `--autostash` put aside, and at least one, for the rebase itself, also when git does not have what
/// was put aside any more. Zero without a rebase.
fn changes_in_rebase(path: &Path) -> Result<usize, GitError> {
    let Some(rebase) = rebase_in(path)? else {
        return Ok(0);
    };
    let Some(aside) = kept_commit(&rebase, "autostash")? else {
        return Ok(1);
    };
    if !has_commit(path, &aside)? {
        return Ok(1);
    }
    let before = format!("{aside}^1");
    let files = ["diff-tree", "-r", "--name-only", &before, &aside];
    Ok(lines_of(path, &files)?.max(1))
}

/// The commits of the branch that is rebased in the worktree at `path` that neither HEAD nor a remote has: git moves the
/// branch only when the rebase ends. One when git does not have its last commit any more: how many there were is not known.
fn unpushed_in_rebase(path: &Path) -> Result<usize, GitError> {
    let Some(rebase) = rebase_in(path)? else {
        return Ok(0);
    };
    match kept_commit(&rebase, "orig-head")? {
        Some(branch) if has_commit(path, &branch)? => {
            lines_of(path, &["rev-list", &branch, "--not", "HEAD", "--remotes"])
        }
        Some(_) => Ok(1),
        None => Ok(0),
    }
}

/// Check if a worktree has unpushed commits. Those of a branch that follows none do not count, because the branch stays.
/// Without a branch, those count that nothing else has.
pub fn has_unpushed_commits(worktree_path: &Path) -> Result<bool, GitError> {
    if run_git_at(worktree_path, &["symbolic-ref", "--quiet", "HEAD"]).is_err() {
        let nowhere_else = [
            "rev-list",
            "HEAD",
            "--not",
            "--branches",
            "--tags",
            "--remotes",
        ];
        return Ok(lines_of(worktree_path, &nowhere_else)? > 0);
    }
    // First check if there's an upstream configured
    if run_git_at(worktree_path, &["rev-parse", "--abbrev-ref", "@{u}"]).is_err() {
        return Ok(false);
    }

    // Check for commits that are ahead of upstream
    let output = run_git_at(worktree_path, &["log", "@{u}..", "--oneline"])?;
    Ok(!output.is_empty())
}

/// The work in the worktree at `worktree_path` that is nowhere else.
///
/// A commit counts when no branch of a remote, as last fetched, has it: also on a branch that follows none, which
/// [`has_unpushed_commits`] lets pass. In a submodule every branch, stash and tag counts, because its clone goes with
/// the worktree. The files are those of [`uncommitted_changes`].
pub fn unsaved_work(worktree_path: &Path) -> Result<crate::UnsavedWork, GitError> {
    Ok(crate::UnsavedWork {
        uncommitted: uncommitted_changes(worktree_path)?,
        commits: unpushed_commits(worktree_path)?,
    })
}

/// The commits in the worktree at `worktree_path` that are on no remote, as [`unsaved_work`] counts them. It also
/// counts them when files of the worktree are missing.
pub fn unpushed_commits(worktree_path: &Path) -> Result<CommitsAt, GitError> {
    // HEAD names no commit in a repository that has none.
    let head = match run_git_at(worktree_path, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
        Ok(commit) => Some(HeadCommit {
            // Of the commit that was read, also when another one is checked out meanwhile.
            unpushed: lines_of(worktree_path, &["rev-list", &commit, "--not", "--remotes"])?,
            commit,
        }),
        Err(_) => None,
    };
    Ok(CommitsAt {
        head,
        in_rebase: unpushed_in_rebase(worktree_path)?,
        in_submodules: unpushed_in_submodules(worktree_path)?,
    })
}

/// The commits of the clone at `path` that are on no remote, whatever holds them: a branch, HEAD, a stash or a tag.
pub fn unpushed_in_clone(path: &Path) -> Result<UnpushedCommits, GitError> {
    unpushed_in(path, &[])
}

/// The same in the git directory at `path` itself, and in those of its submodules that it keeps. No worktree has to be
/// there.
pub fn unpushed_in_git_directory(path: &Path) -> Result<UnpushedCommits, GitError> {
    let mut commits = unpushed_in(path, ITSELF)?;
    for submodule in submodules_kept_in(path)? {
        commits += unpushed_in(&submodule, ITSELF)?;
    }
    Ok(commits)
}

/// Has git take the directory it runs in as the git directory. The one of a submodule names a worktree, which git would
/// go to first, and which may be gone.
const ITSELF: &[&str] = &["--git-dir=.", "--work-tree=."];

/// What git writes for `args` in the git directory at `path` itself, as [`output_in`] does for a repository.
pub fn output_in_git_directory(path: &Path, args: &[&str]) -> Result<Vec<u8>, GitError> {
    output_in(path, &[ITSELF, args].concat())
}

/// The commit of each stash in the repository that git finds at `path` with `options`, one in a line. Its ref names the
/// newest alone, and the others are in the log of that.
fn stashes_in(path: &Path, options: &[&str]) -> Result<String, GitError> {
    let asked = ["for-each-ref", "refs/stash"];
    if output_in(path, &[options, &asked].concat())?.is_empty() {
        return Ok(String::new());
    }
    let logged = ["rev-list", "--walk-reflogs", "refs/stash", "--"];
    let logged = output_in(path, &[options, &logged].concat())?;
    Ok(String::from_utf8_lossy(&logged).into_owned())
}

/// The commits that are on no remote in the repository that git finds at `path` with `options`.
fn unpushed_in(path: &Path, options: &[&str]) -> Result<UnpushedCommits, GitError> {
    let stashes = stashes_in(path, options)?;
    let stashes: Vec<&str> = stashes.lines().collect();
    let count = |held: &[&str]| -> Result<usize, GitError> {
        let of_all = [
            options,
            &["rev-list"],
            held,
            &stashes,
            &["--not", "--remotes"],
        ];
        let commits = output_in(path, &of_all.concat())?;
        Ok(commits.iter().filter(|byte| **byte == b'\n').count())
    };
    let all = count(&["--all"])?;
    if all == 0 || output_in(path, &[options, &["remote"]].concat())?.is_empty() {
        return Ok(UnpushedCommits {
            unpushed: all,
            only_tagged: 0,
        });
    }
    let unpushed = count(&["--exclude=refs/tags/*", "--all"])?;
    Ok(UnpushedCommits {
        unpushed,
        only_tagged: all.saturating_sub(unpushed),
    })
}

/// The commits that are on no remote, as [`unpushed_in_clone`] counts them, in each repository that the index of the
/// checkout at `path` links to, in those of theirs, and in each that git keeps of a submodule that is not checked out:
/// it was deinitialised, or another commit has it.
///
/// `git submodule` fails on a link that `.gitmodules` does not name, as of a repository that was added as it is.
pub fn unpushed_in_submodules(path: &Path) -> Result<UnpushedCommits, GitError> {
    let mut clones = BTreeSet::new();
    let mut checkouts = vec![path.to_path_buf()];
    while let Some(checkout) = checkouts.pop() {
        let git_directory = git_directory_of(&checkout)?;
        clones.extend(submodules_kept_in(&git_directory)?);
        if checkout != path {
            clones.insert(git_directory);
        }
        checkouts.extend(checked_out_in(&checkout)?);
    }
    let mut commits = UnpushedCommits::default();
    for clone in clones {
        commits += unpushed_in(&clone, ITSELF)?;
    }
    Ok(commits)
}

/// Those of [`links_in`] that are checked out. Without a `.git` nothing is there, and a symbolic link leads to a
/// repository that stays.
fn checked_out_in(path: &Path) -> Result<Vec<PathBuf>, GitError> {
    let mut links = links_in(path)?;
    links.retain(|link| !link.is_symlink() && link.join(".git").exists());
    Ok(links)
}

/// Where the index of the checkout at `path` links to another repository, as to a submodule.
fn links_in(path: &Path) -> Result<Vec<PathBuf>, GitError> {
    let index = output_in(path, &["ls-files", "--stage", "-z"])?;
    let links = index.split(|byte| *byte == 0).filter_map(|entry| {
        let of_link = entry.strip_prefix(b"160000 ")?;
        let tab = of_link.iter().position(|byte| *byte == b'\t')?;
        Some(path.join(OsStr::from_bytes(of_link.get(tab + 1..)?)))
    });
    Ok(links.collect())
}

/// Another repository or worktree in the worktree at `path`, at any depth, when there is one. A submodule is none.
///
/// Git removes one in a directory that it ignores together with the worktree, and says nothing of it.
///
/// Only the removal of an issue's worktree by the old factory asks this, and it leaves with that. For a workspace,
/// `nested.rs` in `komrade_workspaces_git` finds them, and names every one.
pub fn other_repository_in(path: &Path) -> Result<Option<PathBuf>, GitError> {
    let mut links = links_in(path)?;
    let mut to_search = vec![path.to_path_buf()];
    while let Some(directory) = to_search.pop() {
        let has = |name: &str| directory.join(name).symlink_metadata().is_ok();
        let is_one = has(".git") || (has("HEAD") && has("objects") && has("refs"));
        if is_one && directory != path {
            if !links.contains(&directory) {
                return Ok(Some(directory));
            }
            links.extend(links_in(&directory)?);
        }
        let below = directories_in(&directory)?.into_iter();
        to_search.extend(below.filter(|it| !it.ends_with(".git")));
    }
    Ok(None)
}

/// Every file that git tracks in the worktree at `path`, by its path below it, as its index has them. A symbolic link is
/// one, and a submodule is none. One in a conflict is there more than once. One that a sparse checkout leaves out is
/// there too.
///
/// It fails when git cannot read the index, and in two cases that git itself does not tell: when there is none, of which
/// it says that it tracks nothing, and when it was cut off, of which it lists what is left with names that no file has.
pub fn tracked(path: &Path) -> Result<Vec<PathBuf>, GitError> {
    let asked = ["rev-parse", "--show-object-format", "--absolute-git-dir"];
    let output = output_in(path, &asked)?;
    let output = output.strip_suffix(b"\n").unwrap_or(&output);
    let format_ends = output.iter().position(|byte| *byte == b'\n');
    let (format, directory) = output.split_at(format_ends.unwrap_or(output.len()));
    let directory = directory.strip_prefix(b"\n").unwrap_or(directory);
    let index = Path::new(OsStr::from_bytes(directory)).join("index");
    let read = std::fs::read(&index).map_err(|error| {
        GitError::Other(format!("no index is read at {}: {error}", index.display()))
    })?;
    // The backend knows no other hash, so an index with one is taken as git reads it.
    if format == b"sha1" && !has_its_checksum(&read) {
        return Err(GitError::Other(format!(
            "the index at {} is broken: its checksum is another one",
            index.display()
        )));
    }
    let index = output_in(path, &["ls-files", "--stage", "-z"])?;
    let entries = index.split(|byte| *byte == 0);
    let files = entries.filter(|entry| !entry.starts_with(b"160000 "));
    let paths = files.filter_map(|entry| {
        let tab = entry.iter().position(|byte| *byte == b'\t')?;
        Some(PathBuf::from(OsStr::from_bytes(entry.get(tab + 1..)?)))
    });
    Ok(paths.collect())
}

/// Whether `index` ends with the checksum of the rest of it. git writes it and compares it in `git fsck` alone. With
/// `index.skipHash` it writes zeros in its place.
fn has_its_checksum(index: &[u8]) -> bool {
    let kind = gix::hash::Kind::Sha1;
    let Some(end) = index.len().checked_sub(kind.len_in_bytes()) else {
        return false;
    };
    let (content, checksum) = index.split_at(end);
    if checksum.iter().all(|byte| *byte == 0) {
        return true;
    }
    let mut hasher = gix::hash::hasher(kind);
    hasher.update(content);
    hasher
        .try_finalize()
        .is_ok_and(|of_content| of_content.as_slice() == checksum)
}

/// The git directory of the checkout at `path`, with no symbolic link in it.
pub(crate) fn git_directory_of(path: &Path) -> Result<PathBuf, GitError> {
    let output = output_in(path, &["rev-parse", "--absolute-git-dir"])?;
    let directory = output.strip_suffix(b"\n").unwrap_or(&output);
    Ok(PathBuf::from(OsStr::from_bytes(directory)))
}

/// The git directories of submodules in the one at `git_directory`: of its own checkout, of its linked worktrees, and of
/// the submodules in those, whether they are checked out or not.
pub fn submodules_kept_in(git_directory: &Path) -> Result<BTreeSet<PathBuf>, GitError> {
    let mut kept = BTreeSet::new();
    let mut git_directories = vec![git_directory.to_path_buf()];
    while let Some(directory) = git_directories.pop() {
        let of_worktrees = directories_in(&directory.join("worktrees"))?;
        let mut to_search: Vec<_> = of_worktrees.iter().map(|it| it.join("modules")).collect();
        to_search.push(directory.join("modules"));
        while let Some(directory) = to_search.pop() {
            // One of the two is enough: git says what is wrong with one that is not whole. The name of a submodule may
            // have several parts, each a directory.
            let is_one =
                directory.join("HEAD").is_file() || directory.join("objects/pack").is_dir();
            if is_one {
                git_directories.push(directory.clone());
                kept.insert(directory);
            } else {
                to_search.extend(directories_in(&directory)?);
            }
        }
    }
    Ok(kept)
}

/// The directories in the one at `path`. None when nothing is there.
fn directories_in(path: &Path) -> Result<Vec<PathBuf>, GitError> {
    let read = || -> std::io::Result<Vec<PathBuf>> {
        let mut directories = Vec::new();
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                directories.push(entry.path());
            }
        }
        Ok(directories)
    };
    match read() {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        read => {
            read.map_err(|error| GitError::CommandError(format!("`{}`: {error}", path.display())))
        }
    }
}

fn lines_of(worktree_path: &Path, args: &[&str]) -> Result<usize, GitError> {
    run_git_at(worktree_path, args)
        .map(|output| output.lines().filter(|line| !line.is_empty()).count())
}

/// Parse `git diff --numstat` output into (added, removed) totals.
fn parse_numstat(output: &str) -> (u32, u32) {
    let mut added = 0u32;
    let mut removed = 0u32;
    for line in output.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 2 {
            // Binary files show "-" instead of numbers
            if let Ok(a) = parts[0].parse::<u32>() {
                added += a;
            }
            if let Ok(r) = parts[1].parse::<u32>() {
                removed += r;
            }
        }
    }
    (added, removed)
}

/// Remove a worktree using a git command run from a specific repo path.
///
/// Git refuses to remove a worktree containing submodules unless forced,
/// even a clean one. Such a worktree is forced once nothing in it would be
/// lost: no changes anywhere, and no commits in a submodule that no remote
/// has.
pub fn remove_worktree(
    repo_path: &Path,
    worktree_path: &Path,
    force: bool,
) -> Result<(), GitError> {
    let force = force || removable_despite_submodules(worktree_path)?;
    let path_str = worktree_path.display().to_string();
    let mut args = vec!["worktree", "remove", &path_str];

    if force {
        args.push("--force");
    }

    run_git_at(repo_path, &args).map_err(|e| GitError::WorktreeError(e.to_string()))?;
    Ok(())
}

/// Whether the worktree has submodules and holds no work, so forcing its
/// removal loses nothing. An error when it has submodules and holds work.
fn removable_despite_submodules(worktree_path: &Path) -> Result<bool, GitError> {
    if !has_submodules(worktree_path) {
        return Ok(false);
    }
    if has_uncommitted_changes(worktree_path)? {
        return Err(GitError::WorktreeError(
            "the worktree or one of its submodules has uncommitted changes".to_string(),
        ));
    }
    if unpushed_in_submodules(worktree_path)? != UnpushedCommits::default() {
        return Err(GitError::WorktreeError(
            "a submodule has commits that are not pushed".to_string(),
        ));
    }
    Ok(true)
}

/// Whether the worktree's index names submodules, initialised or not.
/// A path that is no worktree has none.
fn has_submodules(worktree_path: &Path) -> bool {
    run_git_at(worktree_path, &["submodule", "status", "--recursive"])
        .is_ok_and(|status| !status.is_empty())
}

/// Run a git command asynchronously at a specific path and return the output.
async fn run_git_at_async(path: PathBuf, args: Vec<String>) -> Result<String, GitError> {
    let output = tokio::process::Command::new("git")
        .args(["-C".to_string(), path.display().to_string()])
        .args(&args)
        .output()
        .await
        .map_err(|e| GitError::CommandError(e.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(GitError::CommandError(stderr.to_string()));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Gather aggregated git status for a working directory.
///
/// Uses at most 3 git subprocess calls, concurrently where possible:
/// 1. `git status --porcelain` for uncommitted count
/// 2. `git rev-list @{u}..HEAD --count` for unpushed count (0 when there is no upstream)
/// 3. `git diff --numstat <base>...HEAD` for line stats (skipped if no base branch)
pub async fn status_async(
    path: PathBuf,
    base_branch: Option<String>,
) -> Result<crate::GitStatus, GitError> {
    let porcelain =
        run_git_at_async(path.clone(), vec!["status".into(), "--porcelain".into()]).await?;
    let uncommitted = porcelain.lines().filter(|l| !l.is_empty()).count() as u32;

    let unpushed_fut = run_git_at_async(
        path.clone(),
        vec!["rev-list".into(), "@{u}..HEAD".into(), "--count".into()],
    );

    let diff_fut = async {
        match base_branch {
            Some(base) => {
                let range = format!("{}...HEAD", base);
                run_git_at_async(path.clone(), vec!["diff".into(), "--numstat".into(), range])
                    .await
                    .ok()
            }
            None => None,
        }
    };

    let (unpushed_result, diff_result) = tokio::join!(unpushed_fut, diff_fut);

    let unpushed = unpushed_result
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);

    let (lines_added, lines_removed) = match diff_result {
        Some(numstat) => parse_numstat(&numstat),
        None => (0, 0),
    };

    Ok(crate::GitStatus {
        uncommitted,
        unpushed,
        lines_added,
        lines_removed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) -> String {
        let identity = ["-c", "user.name=test", "-c", "user.email=test@example.com"];
        // Its upkeep would go on in the background, in a directory that the test removes.
        let no_upkeep = ["-c", "maintenance.auto=false", "-c", "gc.auto=0"];
        run_git_at(dir, &[&identity[..], &no_upkeep, args].concat()).unwrap()
    }

    /// An origin with one commit on `main`, a clone of it, and a second
    /// commit on the origin's `main` the clone has not seen.
    fn origin_ahead_of_clone(tmp: &Path) -> (PathBuf, String) {
        let origin = tmp.join("origin");
        std::fs::create_dir_all(&origin).unwrap();
        git(&origin, &["init", "--quiet", "--initial-branch", "main"]);
        git(
            &origin,
            &["commit", "--quiet", "--allow-empty", "-m", "first"],
        );
        let clone = tmp.join("clone");
        git(tmp, &["clone", "--quiet", "origin", "clone"]);
        git(
            &origin,
            &["commit", "--quiet", "--allow-empty", "-m", "second"],
        );
        (clone, git(&origin, &["rev-parse", "main"]))
    }

    #[test]
    fn ignored_keeps_only_the_paths_git_ignores() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        run_git_at(dir, &["init", "--quiet"]).unwrap();
        std::fs::write(dir.join(".gitignore"), "target/\n").unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::create_dir_all(dir.join("api/target")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let paths = [
            PathBuf::from("api/target"),
            PathBuf::from("src"),
            PathBuf::from("target"),
        ];

        assert_eq!(
            ignored(dir, &paths).unwrap(),
            vec![PathBuf::from("api/target"), PathBuf::from("target")]
        );
        assert_eq!(ignored(dir, &paths[1..2]).unwrap(), Vec::<PathBuf>::new());
    }

    #[test]
    fn commits_of_a_repository_that_was_added_without_a_submodule_are_unpushed() {
        let tmp = tempfile::tempdir().unwrap();
        let (clone, _) = origin_ahead_of_clone(tmp.path());
        let inner = clone.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        git(&inner, &["init", "--quiet", "--initial-branch", "main"]);
        git(
            &inner,
            &["commit", "--quiet", "--allow-empty", "-m", "nowhere else"],
        );
        git(&clone, &["add", "inner"]);

        let work = unsaved_work(&clone).unwrap();

        assert_eq!((work.uncommitted, work.commits.all().unpushed), (1, 1));
    }

    #[test]
    fn git_does_not_go_on_to_the_repository_around_a_directory_that_is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let (clone, _) = origin_ahead_of_clone(tmp.path());
        let broken = clone.join("broken");
        std::fs::create_dir_all(broken.join(".git")).unwrap();

        assert!(run_git_at(&broken, &["status", "--porcelain"]).is_ok());
        assert!(output_in(&broken, &["status", "--porcelain"]).is_err());
    }

    #[test]
    fn parse_numstat_counts_lines() {
        let input = "10\t5\tsrc/main.rs\n3\t0\tsrc/lib.rs";
        assert_eq!(parse_numstat(input), (13, 5));
    }

    #[test]
    fn parse_numstat_skips_binary_files() {
        let input = "-\t-\timage.png\n10\t2\tsrc/main.rs";
        assert_eq!(parse_numstat(input), (10, 2));
    }

    #[test]
    fn parse_numstat_empty_input() {
        assert_eq!(parse_numstat(""), (0, 0));
    }

    #[test]
    fn a_status_that_is_not_understood_is_no_status_without_changes() {
        let renamed = changed_in(b"R  new\0old\0?? other\0").unwrap();
        assert_eq!(renamed, ["new", "other"]);
        assert!(changed_in(b"").unwrap().is_empty());
        assert!(changed_in(b" M one\0# something\0").is_err());
    }
}
