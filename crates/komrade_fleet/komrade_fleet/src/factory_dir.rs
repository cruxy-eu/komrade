//! Where a factory is on a machine.

use std::fmt;
use std::path::{Component, Path, PathBuf};

use komrade_kernel::FactoryName;

/// The directory of a factory on one machine: an absolute path, with no `.` and no `..` in it.
///
/// Everything below it is the factory's, but what is below the directory of another factory deeper down.
/// Two texts of one path, as `/git/kp` and `/git//kp/`, are one directory. Whether two paths reach one directory
/// through a symbolic link is for the edge to say, which hands in the path that the machine knows it by.
///
/// ```
/// use komrade_fleet::FactoryDir;
///
/// let kp = FactoryDir::new("/git/cymo/kp/").expect("a directory");
/// assert_eq!(kp.to_string(), "/git/cymo/kp");
/// assert!(FactoryDir::new("git/cymo/kp").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FactoryDir(PathBuf);

/// Why a text is no directory of a factory.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FactoryDirError {
    /// The path does not start at the root.
    #[error("the directory `{text}` is no absolute path")]
    NotAbsolute { text: String },
    /// The path goes up with `..`, so what it names depends on what is on disk.
    #[error("the directory `{text}` has a `..` in it")]
    GoesUp { text: String },
}

impl FactoryDir {
    /// The directory that `text` names.
    ///
    /// # Errors
    ///
    /// [`FactoryDirError`] when it is no absolute path, or has a `..` in it.
    pub fn new(text: &str) -> Result<Self, FactoryDirError> {
        let path = Path::new(text);
        if !path.is_absolute() {
            return Err(FactoryDirError::NotAbsolute {
                text: text.to_owned(),
            });
        }
        if path
            .components()
            .any(|component| component == Component::ParentDir)
        {
            return Err(FactoryDirError::GoesUp {
                text: text.to_owned(),
            });
        }
        Ok(Self(path.components().collect()))
    }

    /// The directory called `name` in this one.
    #[must_use]
    pub fn of(&self, name: &FactoryName) -> Self {
        Self(self.0.join(name.to_string()))
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// Whether `path` is this directory, or is below it.
    pub fn holds(&self, path: &Path) -> bool {
        path.starts_with(&self.0)
    }
}

impl fmt::Display for FactoryDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_is_an_absolute_path_and_one_path_is_one_directory() {
        let kp = FactoryDir::new("/git/kp").expect("a directory");

        assert_eq!(FactoryDir::new("/git/./kp//"), Ok(kp.clone()));
        assert_eq!(
            FactoryDir::new("~/git/kp"),
            Err(FactoryDirError::NotAbsolute {
                text: "~/git/kp".into()
            })
        );
        assert_eq!(
            FactoryDir::new("/git/kp/../gmq"),
            Err(FactoryDirError::GoesUp {
                text: "/git/kp/../gmq".into()
            })
        );
    }

    #[test]
    fn a_directory_holds_itself_and_what_is_below_it_by_whole_names() {
        let kp = FactoryDir::new("/git/kp").expect("a directory");

        assert!(kp.holds(Path::new("/git/kp")));
        assert!(kp.holds(Path::new("/git/kp/0.19/main")));
        assert!(!kp.holds(Path::new("/git/kp-docs")));
    }
}
