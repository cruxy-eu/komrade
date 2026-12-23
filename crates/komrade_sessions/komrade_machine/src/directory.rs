//! Whether the directory of a session is there.

use std::io::ErrorKind;
use std::path::Path;

/// What this machine sees of a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Directory {
    There,
    /// It is no more: the directory above it is there and holds other things, and not this one.
    Gone,
    /// It cannot be looked at now, and may be there still.
    Unreachable {
        reason: String,
    },
}

impl Directory {
    /// A disk that is not mounted leaves nothing behind, or an empty directory, so what is missing is only gone when
    /// something else is next to where it was.
    pub(crate) fn at(path: &Path) -> Self {
        match path.metadata() {
            Ok(_) => return Self::There,
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Self::Unreachable {
                    reason: format!("`{}` cannot be read: {error}", path.display()),
                };
            }
            Err(_) => {}
        }
        if path.is_symlink() {
            return Self::Unreachable {
                reason: format!(
                    "`{}` is a link to what is not there, so its disk may be missing",
                    path.display()
                ),
            };
        }
        let Some(above) = path.parent() else {
            return Self::Unreachable {
                reason: format!("nothing is above `{}`", path.display()),
            };
        };
        let first = std::fs::read_dir(above).and_then(|mut entries| entries.next().transpose());
        match first {
            Ok(Some(_)) => Self::Gone,
            Ok(None) => Self::Unreachable {
                reason: format!("`{}` is empty, so its disk may be missing", above.display()),
            },
            Err(error) => Self::Unreachable {
                reason: format!("`{}` cannot be read: {error}", above.display()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    fn is_unreachable(path: &Path) -> bool {
        matches!(Directory::at(path), Directory::Unreachable { .. })
    }

    #[test]
    fn a_directory_is_gone_when_something_else_is_next_to_where_it_was() {
        let dir = tempdir().unwrap();
        let one = dir.path().join("one");
        std::fs::create_dir(&one).unwrap();
        std::fs::create_dir(dir.path().join("two")).unwrap();

        let before = Directory::at(&one);
        std::fs::remove_dir(&one).unwrap();

        assert_eq!(before, Directory::There);
        assert_eq!(Directory::at(&one), Directory::Gone);
    }

    #[test]
    fn a_directory_whose_disk_may_be_missing_is_not_gone() {
        let dir = tempdir().unwrap();
        let empty = dir.path().join("mounted-here");
        std::fs::create_dir(&empty).unwrap();

        assert!(is_unreachable(&empty.join("one")));
        assert!(is_unreachable(&dir.path().join("not-mounted/one")));
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_behind_a_link_to_what_is_not_there_is_not_gone() {
        let dir = tempdir().unwrap();
        let link = dir.path().join("one");
        std::os::unix::fs::symlink("/not-mounted/one", &link).unwrap();

        assert!(is_unreachable(&link));
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_that_cannot_be_looked_at_is_not_gone() {
        let dir = tempdir().unwrap();
        // No file has anything below it, whoever asks: a permission would not hold root back.
        let file = dir.path().join("file");
        std::fs::write(&file, "").unwrap();

        assert!(is_unreachable(&file.join("one")));
    }
}
