//! File copying functionality for worktrees using glob patterns.

use crate::config::WorktreeCopyConfig;
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::fs;
use std::io;
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum CopyError {
    #[error("Failed to read directory: {0}")]
    ReadDir(#[source] io::Error),
    #[error("Failed to copy file {path}: {source}")]
    CopyFile { path: String, source: io::Error },
    #[error("Failed to create directory {path}: {source}")]
    CreateDir { path: String, source: io::Error },
    #[error("Invalid glob pattern '{pattern}': {source}")]
    InvalidPattern {
        pattern: String,
        source: globset::Error,
    },
}

/// Builds a GlobSet from a list of glob patterns.
fn build_glob_set(patterns: &[String]) -> Result<GlobSet, CopyError> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let glob = Glob::new(pattern).map_err(|e| CopyError::InvalidPattern {
            pattern: pattern.clone(),
            source: e,
        })?;
        builder.add(glob);
    }
    builder.build().map_err(|e| CopyError::InvalidPattern {
        pattern: "<combined>".to_string(),
        source: e,
    })
}

/// Determines whether a path should be copied based on include/exclude patterns.
///
/// The path should be relative to the source directory (e.g., ".envrc", "config/settings.json").
fn should_copy(relative_path: &Path, include: &GlobSet, exclude: &GlobSet) -> bool {
    let path_str = relative_path.to_string_lossy();

    // Must match at least one include pattern
    if !include.is_match(&*path_str) {
        return false;
    }

    // Must not match any exclude pattern
    !exclude.is_match(&*path_str)
}

/// Copies files from source to destination based on the copy configuration.
///
/// - `source`: The source worktree directory to copy from
/// - `dest`: The destination worktree directory to copy to
/// - `config`: The copy configuration with include/exclude patterns
///
/// Returns the number of files copied.
pub fn copy_files(source: &Path, dest: &Path, config: &WorktreeCopyConfig) -> Result<usize, CopyError> {
    // If no include patterns, nothing to copy
    if config.include.is_empty() {
        return Ok(0);
    }

    let include = build_glob_set(&config.include)?;
    let exclude = build_glob_set(&config.exclude)?;

    copy_recursive(source, dest, source, &include, &exclude)
}

/// Recursively copies files matching the patterns.
fn copy_recursive(
    current: &Path,
    dest_base: &Path,
    source_base: &Path,
    include: &GlobSet,
    exclude: &GlobSet,
) -> Result<usize, CopyError> {
    let mut count = 0;

    let entries = fs::read_dir(current).map_err(CopyError::ReadDir)?;

    for entry in entries {
        let entry = entry.map_err(CopyError::ReadDir)?;
        let path = entry.path();

        // Skip .git directory
        if path.file_name().is_some_and(|n| n == ".git") {
            continue;
        }

        let relative = path
            .strip_prefix(source_base)
            .expect("path should be under source_base");

        if path.is_dir() {
            // Recurse into directories
            count += copy_recursive(&path, dest_base, source_base, include, exclude)?;
        } else if should_copy(relative, include, exclude) {
            // Copy the file
            let dest_path = dest_base.join(relative);

            // Create parent directories if needed
            if let Some(parent) = dest_path.parent() {
                if !parent.exists() {
                    fs::create_dir_all(parent).map_err(|e| CopyError::CreateDir {
                        path: parent.display().to_string(),
                        source: e,
                    })?;
                }
            }

            fs::copy(&path, &dest_path).map_err(|e| CopyError::CopyFile {
                path: path.display().to_string(),
                source: e,
            })?;
            count += 1;
        }
    }

    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_should_copy_basic() {
        let include = build_glob_set(&vec![".envrc".to_string()]).unwrap();
        let exclude = build_glob_set(&vec![]).unwrap();

        assert!(should_copy(Path::new(".envrc"), &include, &exclude));
        assert!(!should_copy(Path::new("other.txt"), &include, &exclude));
    }

    #[test]
    fn test_should_copy_with_exclude() {
        let include = build_glob_set(&vec!["**/*.json".to_string()]).unwrap();
        let exclude = build_glob_set(&vec!["**/secret.json".to_string()]).unwrap();

        assert!(should_copy(Path::new("config.json"), &include, &exclude));
        assert!(should_copy(
            Path::new("dir/settings.json"),
            &include,
            &exclude
        ));
        assert!(!should_copy(Path::new("secret.json"), &include, &exclude));
        assert!(!should_copy(
            Path::new("dir/secret.json"),
            &include,
            &exclude
        ));
    }

    #[test]
    fn test_should_copy_glob_patterns() {
        let include = build_glob_set(&vec![
            ".envrc".to_string(),
            "*.local".to_string(),
            "config/**".to_string(),
        ])
        .unwrap();
        let exclude = build_glob_set(&vec![]).unwrap();

        assert!(should_copy(Path::new(".envrc"), &include, &exclude));
        assert!(should_copy(Path::new("settings.local"), &include, &exclude));
        assert!(should_copy(
            Path::new("config/database.yml"),
            &include,
            &exclude
        ));
        assert!(should_copy(
            Path::new("config/nested/deep.yml"),
            &include,
            &exclude
        ));
        assert!(!should_copy(Path::new("src/main.rs"), &include, &exclude));
    }

    #[test]
    fn test_copy_files_empty_config() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source");
        let dest = dir.path().join("dest");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&dest).unwrap();

        fs::write(source.join("file.txt"), "content").unwrap();

        let config = WorktreeCopyConfig::default();
        let count = copy_files(&source, &dest, &config).unwrap();

        assert_eq!(count, 0);
        assert!(!dest.join("file.txt").exists());
    }

    #[test]
    fn test_copy_files_with_patterns() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source");
        let dest = dir.path().join("dest");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&dest).unwrap();

        // Create test files
        fs::write(source.join(".envrc"), "export FOO=bar").unwrap();
        fs::write(source.join("README.md"), "# Readme").unwrap();
        fs::create_dir_all(source.join("config")).unwrap();
        fs::write(source.join("config/settings.json"), "{}").unwrap();

        let config = WorktreeCopyConfig {
            include: vec![".envrc".to_string(), "config/**".to_string()],
            exclude: vec![],
        };
        let count = copy_files(&source, &dest, &config).unwrap();

        assert_eq!(count, 2);
        assert!(dest.join(".envrc").exists());
        assert!(dest.join("config/settings.json").exists());
        assert!(!dest.join("README.md").exists());
    }

    #[test]
    fn test_copy_files_with_exclude() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source");
        let dest = dir.path().join("dest");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&dest).unwrap();

        // Create test files
        fs::create_dir_all(source.join("config")).unwrap();
        fs::write(source.join("config/settings.json"), "{}").unwrap();
        fs::write(source.join("config/secrets.json"), "secret").unwrap();

        let config = WorktreeCopyConfig {
            include: vec!["config/**".to_string()],
            exclude: vec!["**/secrets.json".to_string()],
        };
        let count = copy_files(&source, &dest, &config).unwrap();

        assert_eq!(count, 1);
        assert!(dest.join("config/settings.json").exists());
        assert!(!dest.join("config/secrets.json").exists());
    }

    #[test]
    fn test_copy_files_skips_git_directory() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source");
        let dest = dir.path().join("dest");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&dest).unwrap();

        // Create .git directory with a file
        fs::create_dir_all(source.join(".git")).unwrap();
        fs::write(source.join(".git/config"), "[core]").unwrap();
        fs::write(source.join(".envrc"), "export FOO=bar").unwrap();

        let config = WorktreeCopyConfig {
            include: vec!["**/*".to_string()],
            exclude: vec![],
        };
        let count = copy_files(&source, &dest, &config).unwrap();

        assert_eq!(count, 1);
        assert!(dest.join(".envrc").exists());
        assert!(!dest.join(".git").exists());
    }

    #[test]
    fn test_copy_preserves_directory_structure() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source");
        let dest = dir.path().join("dest");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&dest).unwrap();

        // Create nested structure
        fs::create_dir_all(source.join("a/b/c")).unwrap();
        fs::write(source.join("a/b/c/deep.txt"), "deep").unwrap();

        let config = WorktreeCopyConfig {
            include: vec!["**/*.txt".to_string()],
            exclude: vec![],
        };
        let count = copy_files(&source, &dest, &config).unwrap();

        assert_eq!(count, 1);
        assert!(dest.join("a/b/c/deep.txt").exists());
        assert_eq!(
            fs::read_to_string(dest.join("a/b/c/deep.txt")).unwrap(),
            "deep"
        );
    }
}
