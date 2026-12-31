//! The directories of the projects on this machine, which are made here.

use std::path::Path;

use komrade_fleet::{ProjectDir, ProjectDirs, ProjectDirsError};

/// [`ProjectDirs`] on this machine's disk. It works on Tokio's blocking pool.
#[derive(Debug, Clone, Copy, Default)]
pub struct MachineProjectDirs;

impl ProjectDirs for MachineProjectDirs {
    async fn make(&self, directory: &ProjectDir) -> Result<ProjectDir, ProjectDirsError> {
        let path = directory.as_path().to_path_buf();
        tokio::task::spawn_blocking(move || make(&path))
            .await
            .unwrap_or_else(|error| Err(failed(error)))
    }
}

fn failed(reason: impl ToString) -> ProjectDirsError {
    ProjectDirsError {
        reason: reason.to_string(),
    }
}

/// Makes the directory at `path` when it is not there, and returns it with every symbolic link in it followed.
fn make(path: &Path) -> Result<ProjectDir, ProjectDirsError> {
    std::fs::create_dir_all(path).map_err(failed)?;
    let path = path.canonicalize().map_err(failed)?;
    let text = path
        .to_str()
        .ok_or_else(|| failed("its path is no UTF-8 text"))?;
    ProjectDir::new(text).map_err(failed)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    #[tokio::test]
    async fn a_directory_is_made_with_those_above_it_and_a_link_is_followed() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let root = tmp.path().canonicalize().expect("a path");
        let dir = |path: PathBuf| ProjectDir::new(&path.to_string_lossy()).expect("a directory");
        std::os::unix::fs::symlink(&root, root.join("link")).expect("a link");
        fs::write(root.join("file"), "text").expect("written");

        let made = MachineProjectDirs
            .make(&dir(root.join("link/work/kp")))
            .await;
        let again = MachineProjectDirs.make(&dir(root.join("work/kp"))).await;
        let file = MachineProjectDirs.make(&dir(root.join("file"))).await;

        assert_eq!(made, Ok(dir(root.join("work/kp"))));
        assert_eq!(again, made);
        assert!(root.join("work/kp").is_dir());
        assert!(file.is_err(), "{file:?}");
    }
}
