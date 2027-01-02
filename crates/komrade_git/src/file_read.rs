//! Reading one file of a checkout of the user, and saying which commit has it so.

use std::ffi::OsStr;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

use crate::command::{ignored, output_in};
use crate::{GitoxideBackend, is_checkout, repository_around};

/// Of when a file is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadAs<'a> {
    /// As this commit has it, by any name that git knows for it.
    At(&'a str),
    /// As it is now: of the last commit when that has it so, and from the disk when not.
    ItIs,
}

/// Where a file was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadFrom {
    /// The commit with this hash.
    Commit(String),
    /// The disk, where it is not as in the last commit.
    Disk,
}

/// A file, and which one of which repository it is.
#[derive(Clone, PartialEq, Eq)]
pub struct FileRead {
    /// From the root of its checkout, with `/` between its parts.
    pub path: String,
    pub from: ReadFrom,
    /// The URL of the remote `origin`.
    pub origin: Option<String>,
    pub content: Vec<u8>,
}

/// Without its content, which is for nobody's log.
impl std::fmt::Debug for FileRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FileRead({}, {:?})", self.path, self.from)
    }
}

/// Why a file was not read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FileReadError {
    #[error("there is no such file")]
    NoSuchFile,
    #[error("it is no file")]
    NotAFile,
    #[error("it is in no checkout of a repository")]
    NotInACheckout,
    /// Through a link, or in the directory that git has for itself.
    #[error("it is outside the repository")]
    Outside,
    #[error("git ignores it, so it may hold what nobody else is to see")]
    Ignored,
    #[error("the repository has no commit `{commit}`")]
    NoSuchCommit { commit: String },
    #[error("there is no such file at `{commit}`")]
    NotInCommit { commit: String },
    #[error("it has {bytes} bytes, and at most {most} are read")]
    TooLarge { bytes: u64, most: u64 },
    #[error("its path is no text")]
    PathIsNoText,
    #[error("it could not be read: {reason}")]
    Failed { reason: String },
}

/// Reads the file at `file`, an absolute path, in the repository that the file itself is in.
///
/// One that git ignores now is not read, also at no commit that has it, and a link is followed only within the repository.
///
/// # Errors
///
/// [`FileReadError`], with what to say to whoever named the file.
pub fn read_file(
    file: &Path,
    read_as: ReadAs<'_>,
    most_bytes: u64,
) -> Result<FileRead, FileReadError> {
    let around = file.parent().and_then(repository_around);
    let around = around.ok_or(FileReadError::NotInACheckout)?;
    let root = around.canonicalize().map_err(not_found)?;
    if !is_checkout(&root) {
        return Err(FileReadError::NotInACheckout);
    }
    let resolved = resolved(file, read_as)?;
    let path = path_within(&root, &resolved)?;
    // Whatever git has against this repository is said here, and not taken for a commit that is not there.
    output_in(&root, &["rev-parse", "--git-dir"]).map_err(failed)?;
    // Also at a commit that has it: it may have been committed by mistake, and is ignored since.
    let of_git = ignored(&root, &[PathBuf::from(&path)]).map_err(failed)?;
    if !of_git.is_empty() {
        return Err(FileReadError::Ignored);
    }

    let (from, content) = match read_as {
        ReadAs::At(typed) => {
            let commit = commit_of(&root, typed).ok_or_else(|| FileReadError::NoSuchCommit {
                commit: typed.to_owned(),
            })?;
            let blob =
                blob_at(&root, &commit, &path)?.ok_or_else(|| FileReadError::NotInCommit {
                    commit: typed.to_owned(),
                })?;
            let content = content_of(&root, &blob, most_bytes)?;
            (ReadFrom::Commit(commit), content)
        }
        ReadAs::ItIs => as_it_is(&root, &resolved, &path, most_bytes)?,
    };
    let origin = GitoxideBackend::open(Some(&root), Default::default());
    let origin = origin.and_then(|it| it.origin_url()).map_err(failed)?;
    Ok(FileRead {
        path,
        from,
        origin,
        content,
    })
}

fn as_it_is(
    root: &Path,
    resolved: &Path,
    path: &str,
    most_bytes: u64,
) -> Result<(ReadFrom, Vec<u8>), FileReadError> {
    if !resolved.metadata().map_err(not_found)?.is_file() {
        return Err(FileReadError::NotAFile);
    }
    if let Some(commit) = commit_of(root, "HEAD") {
        // By what the file would be in git, and not by what the index says: somebody may have told git not to look at it.
        let now = output_in(
            root,
            &["hash-object", &format!("--path={path}"), "--", path],
        );
        let now = text_of(now.map_err(failed)?);
        if let Some(blob) = blob_at(root, &commit, path)?
            && blob.id == now
        {
            let content = content_of(root, &blob, most_bytes)?;
            return Ok((ReadFrom::Commit(commit), content));
        }
    }
    let file = std::fs::File::open(resolved).map_err(not_found)?;
    let bytes = file.metadata().map_err(not_found)?.len();
    let mut content = Vec::new();
    // It may grow meanwhile.
    let read = file.take(most_bytes + 1).read_to_end(&mut content);
    read.map_err(not_found)?;
    if content.len() as u64 > most_bytes {
        return Err(FileReadError::TooLarge {
            bytes: bytes.max(most_bytes + 1),
            most: most_bytes,
        });
    }
    Ok((ReadFrom::Disk, content))
}

/// `file` without a link in it. One that is read at a commit need not be on the disk any more.
fn resolved(file: &Path, read_as: ReadAs<'_>) -> Result<PathBuf, FileReadError> {
    match (file.canonicalize(), read_as) {
        (Ok(resolved), _) => Ok(resolved),
        (Err(error), ReadAs::At(_)) if error.kind() == ErrorKind::NotFound => {
            let (Some(above), Some(name)) = (file.parent(), file.file_name()) else {
                return Err(FileReadError::NoSuchFile);
            };
            Ok(resolved(above, read_as)?.join(name))
        }
        (Err(error), ReadAs::At(_) | ReadAs::ItIs) => Err(not_found(error)),
    }
}

/// Where `file` is from `root`, when it is a file of that repository and of no other one.
fn path_within(root: &Path, file: &Path) -> Result<String, FileReadError> {
    let within = file.strip_prefix(root).ok();
    let within = within.filter(|_| file.parent().and_then(repository_around) == Some(root));
    let within = within.ok_or(FileReadError::Outside)?;
    let parts = within.components().map(|part| match part {
        Component::Normal(name) if name.eq_ignore_ascii_case(OsStr::new(".git")) => {
            Err(FileReadError::Outside)
        }
        Component::Normal(name) => name.to_str().ok_or(FileReadError::PathIsNoText),
        Component::Prefix(_) | Component::RootDir | Component::CurDir | Component::ParentDir => {
            Err(FileReadError::Outside)
        }
    });
    Ok(parts.collect::<Result<Vec<_>, _>>()?.join("/"))
}

/// The commit that `typed` names. None when it names none.
fn commit_of(root: &Path, typed: &str) -> Option<String> {
    let commit = format!("{typed}^{{commit}}");
    let arguments = [
        "rev-parse",
        "--verify",
        "--quiet",
        "--end-of-options",
        &commit,
    ];
    output_in(root, &arguments).ok().map(text_of)
}

/// What git has of a file.
struct Blob {
    id: String,
    bytes: u64,
}

/// The file at `path` in `commit`. None when nothing is there.
fn blob_at(root: &Path, commit: &str, path: &str) -> Result<Option<Blob>, FileReadError> {
    let arguments = [
        "--literal-pathspecs",
        "ls-tree",
        "-z",
        "--long",
        commit,
        "--",
        path,
    ];
    let listed = text_of(output_in(root, &arguments).map_err(failed)?);
    // `100644 blob <id> <bytes>`, a tab and the path.
    let Some((said, _)) = listed.split_once('\t') else {
        return Ok(None);
    };
    match said.split_whitespace().collect::<Vec<_>>()[..] {
        ["100644" | "100755", "blob", id, bytes] => Ok(Some(Blob {
            id: id.to_owned(),
            bytes: bytes.parse().map_err(|_| failed("its size is no number"))?,
        })),
        // A directory, a link or a submodule.
        _ => Err(FileReadError::NotAFile),
    }
}

fn content_of(root: &Path, blob: &Blob, most_bytes: u64) -> Result<Vec<u8>, FileReadError> {
    if blob.bytes > most_bytes {
        return Err(FileReadError::TooLarge {
            bytes: blob.bytes,
            most: most_bytes,
        });
    }
    output_in(root, &["cat-file", "blob", &blob.id]).map_err(failed)
}

fn text_of(output: Vec<u8>) -> String {
    String::from_utf8_lossy(&output).trim_end().to_owned()
}

fn not_found(error: std::io::Error) -> FileReadError {
    match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => FileReadError::NoSuchFile,
        _ => failed(error),
    }
}

fn failed(error: impl ToString) -> FileReadError {
    FileReadError::Failed {
        reason: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::process::Command;

    use tempfile::TempDir;

    use super::*;

    const MOST: u64 = 1_000;

    struct Repo {
        dir: TempDir,
    }

    impl Repo {
        /// One with `src/a.rs` committed, and `*.env` ignored.
        fn new() -> Self {
            let repo = Self {
                dir: tempfile::tempdir().unwrap(),
            };
            std::fs::create_dir_all(repo.at("src")).unwrap();
            repo.git(&["init", "--quiet"]);
            repo.write("src/a.rs", "one\n");
            repo.write(".gitignore", "*.env\n");
            repo.commit();
            repo
        }

        fn at(&self, path: &str) -> PathBuf {
            self.dir.path().join("repo").join(path)
        }

        fn write(&self, path: &str, text: &str) {
            std::fs::write(self.at(path), text).unwrap();
        }

        fn git(&self, arguments: &[&str]) -> String {
            let output = Command::new("git")
                .arg("-C")
                .arg(self.at(""))
                .args(["-c", "user.name=a", "-c", "user.email=a@example.com"])
                .args(arguments)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            text_of(output.stdout)
        }

        /// Commits everything, and returns the commit.
        fn commit(&self) -> String {
            self.git(&["add", "--all"]);
            self.git(&["commit", "--quiet", "--message", "a"]);
            self.git(&["rev-parse", "HEAD"])
        }

        fn read(&self, path: &str, read_as: ReadAs<'_>) -> Result<FileRead, FileReadError> {
            read_file(&self.at(path), read_as, MOST)
        }

        /// Where it was read, and what it has.
        fn now(&self, path: &str) -> Result<(ReadFrom, String), FileReadError> {
            let read = self.read(path, ReadAs::ItIs)?;
            Ok((read.from, text_of(read.content)))
        }
    }

    #[test]
    fn a_file_that_is_as_in_the_last_commit_names_it_and_one_that_differs_does_not() {
        let repo = Repo::new();
        let commit = repo.git(&["rev-parse", "HEAD"]);
        let committed = ReadFrom::Commit(commit.clone());
        assert_eq!(repo.now("src/a.rs"), Ok((committed.clone(), "one".into())));

        repo.write("src/a.rs", "two\n");
        let changed = Ok((ReadFrom::Disk, "two".to_owned()));
        assert_eq!(repo.now("src/a.rs"), changed);
        repo.git(&["add", "--all"]);
        assert_eq!(repo.now("src/a.rs"), changed);
        // Git itself says nothing of it then.
        repo.git(&["update-index", "--assume-unchanged", "src/a.rs"]);
        assert_eq!(repo.now("src/a.rs"), changed);
        let at = repo.read("src/a.rs", ReadAs::At(&commit[..7])).unwrap();
        assert_eq!((at.from, at.content), (committed, b"one\n".to_vec()));

        repo.write("src/new.rs", "new\n");
        assert_eq!(repo.now("src/new.rs"), Ok((ReadFrom::Disk, "new".into())));
    }

    #[test]
    fn a_file_is_found_from_the_root_of_the_repository_that_it_is_in() {
        let repo = Repo::new();
        let read = repo.read("src/../src/a.rs", ReadAs::ItIs).unwrap();
        assert_eq!((read.path.as_str(), read.origin), ("src/a.rs", None));
        let origin = "git@github.com:acme/widgets.git";
        repo.git(&["remote", "add", "origin", origin]);
        let read = repo.read("src/a.rs", ReadAs::ItIs).unwrap();
        assert_eq!(read.origin.as_deref(), Some(origin));
        // A path is no pattern.
        repo.write("src/[a].rs", "brackets\n");
        let commit = repo.commit();
        let brackets = Ok((ReadFrom::Commit(commit), "brackets".to_owned()));
        assert_eq!(repo.now("src/[a].rs"), brackets);
    }

    #[test]
    fn a_repository_without_a_commit_has_its_files_on_the_disk() {
        let repo = Repo::new();
        repo.git(&["checkout", "--quiet", "--orphan", "empty"]);
        assert_eq!(repo.now("src/a.rs"), Ok((ReadFrom::Disk, "one".into())));
    }

    #[test]
    fn what_git_ignores_is_not_read_also_when_it_was_committed_once() {
        let repo = Repo::new();
        repo.write("src/.env", "secret\n");
        assert_eq!(repo.now("src/.env"), Err(FileReadError::Ignored));
        repo.git(&["add", "--force", "src/.env"]);
        repo.commit();
        repo.write("src/.env", "another secret\n");
        repo.git(&["rm", "--quiet", "--cached", "src/.env"]);
        assert_eq!(repo.now("src/.env"), Err(FileReadError::Ignored));
    }

    #[test]
    fn what_git_ignores_now_is_not_read_at_a_commit_that_has_it() {
        let repo = Repo::new();
        repo.write("src/.env", "secret\n");
        repo.git(&["add", "--force", "src/.env"]);
        let commit = repo.commit();
        let ignored = Err(FileReadError::Ignored);
        // Git ignores nothing that it has.
        assert!(repo.read("src/.env", ReadAs::At(&commit)).is_ok());

        repo.git(&["rm", "--quiet", "--cached", "src/.env"]);
        assert_eq!(repo.now("src/.env"), Err(FileReadError::Ignored));
        assert_eq!(repo.read("src/.env", ReadAs::At(&commit)), ignored);
        std::fs::remove_file(repo.at("src/.env")).unwrap();
        repo.commit();
        assert_eq!(repo.read("src/.env", ReadAs::At(&commit)), ignored);
    }

    #[test]
    fn nothing_outside_the_repository_is_read_also_through_a_link() {
        let repo = Repo::new();
        let outside = repo.dir.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("key"), "secret\n").unwrap();
        symlink(outside.join("key"), repo.at("src/key")).unwrap();
        symlink(&outside, repo.at("linked")).unwrap();
        for path in ["src/key", "linked/key", ".git/config", "../outside/key"] {
            for read_as in [ReadAs::ItIs, ReadAs::At("HEAD")] {
                let refused = repo.read(path, read_as);
                let refused = refused.expect_err(path);
                let expected = match path {
                    // What git has for itself looks like a bare clone.
                    ".git/config" => FileReadError::NotInACheckout,
                    _ => FileReadError::Outside,
                };
                assert_eq!(refused, expected, "{path}");
            }
        }

        symlink("a.rs", repo.at("src/b.rs")).unwrap();
        let read = repo.read("src/b.rs", ReadAs::ItIs).unwrap();
        assert_eq!(read.path, "src/a.rs");
        let other = Repo::new();
        symlink(other.at("src/a.rs"), repo.at("src/c.rs")).unwrap();
        assert_eq!(repo.now("src/c.rs"), Err(FileReadError::Outside));
    }

    #[test]
    fn a_commit_has_files_that_the_disk_has_not_and_one_that_is_not_there_is_said() {
        let repo = Repo::new();
        repo.git(&["tag", "before"]);
        repo.git(&["rm", "-r", "--quiet", "src"]);
        repo.commit();
        let read = repo.read("src/a.rs", ReadAs::At("before")).unwrap();
        assert_eq!(read.content, b"one\n");
        assert_eq!(repo.now("src/a.rs"), Err(FileReadError::NoSuchFile));

        let commit = "HEAD".to_owned();
        let refused = repo.read("src/a.rs", ReadAs::At("HEAD"));
        assert_eq!(refused, Err(FileReadError::NotInCommit { commit }));
        for commit in ["nowhere", "--all", "HEAD:src"] {
            let refused = repo.read("src/a.rs", ReadAs::At(commit));
            let commit = commit.to_owned();
            assert_eq!(refused, Err(FileReadError::NoSuchCommit { commit }));
        }
        let refused = repo.read("src", ReadAs::At("before"));
        assert_eq!(refused, Err(FileReadError::NotAFile));
    }

    #[test]
    fn a_file_that_is_too_large_is_not_read() {
        let repo = Repo::new();
        repo.write("src/a.rs", &"a".repeat(1_001));
        let too_large = Err(FileReadError::TooLarge {
            bytes: 1_001,
            most: MOST,
        });
        assert_eq!(repo.now("src/a.rs"), too_large);
        repo.commit();
        assert_eq!(repo.now("src/a.rs"), too_large);
    }
}
