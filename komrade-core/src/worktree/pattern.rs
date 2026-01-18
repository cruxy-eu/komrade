//! Pattern matching utilities using glob patterns.
//!
//! Provides consistent pattern matching for both branch names and file paths.
//!
//! Pattern syntax:
//! - `*` matches any sequence of characters except `/`
//! - `**` matches any sequence of characters including `/`
//! - `?` matches any single character except `/`
//! - `[abc]` matches any character in the brackets

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
#[error("Invalid glob pattern '{pattern}': {source}")]
pub struct PatternError {
    pub pattern: String,
    #[source]
    pub source: globset::Error,
}

/// A set of compiled glob patterns for efficient matching.
#[derive(Debug)]
pub struct PatternSet {
    inner: GlobSet,
}

impl PatternSet {
    /// Creates a new PatternSet from a list of glob patterns.
    pub fn new(patterns: &[String]) -> Result<Self, PatternError> {
        let mut builder = GlobSetBuilder::new();
        for pattern in patterns {
            let glob = GlobBuilder::new(pattern)
                .literal_separator(true)
                .build()
                .map_err(|e| PatternError {
                    pattern: pattern.clone(),
                    source: e,
                })?;
            builder.add(glob);
        }
        let inner = builder.build().map_err(|e| PatternError {
            pattern: "<combined>".to_string(),
            source: e,
        })?;
        Ok(Self { inner })
    }

    /// Creates an empty PatternSet that matches nothing.
    pub fn empty() -> Self {
        Self {
            inner: GlobSet::empty(),
        }
    }

    /// Returns true if the text matches any pattern in the set.
    pub fn is_match(&self, text: &str) -> bool {
        self.inner.is_match(text)
    }

    /// Returns true if the path matches any pattern in the set.
    pub fn is_match_path(&self, path: &Path) -> bool {
        self.inner.is_match(path)
    }

    /// Returns true if this set contains no patterns.
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

impl Default for PatternSet {
    fn default() -> Self {
        Self::empty()
    }
}

/// Check if text matches a single glob pattern.
///
/// Supports full glob syntax:
/// - `*` matches any sequence of characters except `/`
/// - `**` matches any sequence of characters including `/`
/// - `?` matches any single character except `/`
/// - `[abc]` matches any character in the brackets
///
/// # Examples
/// ```
/// use komrade_core::worktree::pattern::matches;
///
/// assert!(matches("feat/login", "feat/*"));
/// assert!(matches("feat/auth/oauth", "feat/**"));
/// assert!(!matches("fix/bug", "feat/*"));
/// ```
pub fn matches(text: &str, pattern: &str) -> bool {
    GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
        .map(|g| g.compile_matcher().is_match(text))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_matches_exact() {
        assert!(matches("main", "main"));
        assert!(!matches("main", "master"));
        assert!(!matches("main-branch", "main"));
    }

    #[test]
    fn test_matches_single_star() {
        assert!(matches("feat/foo", "feat/*"));
        assert!(matches("feat/bar", "feat/*"));
        // Single * does not match across /
        assert!(!matches("feat/bar/baz", "feat/*"));
        assert!(!matches("feature/foo", "feat/*"));
    }

    #[test]
    fn test_matches_double_star() {
        assert!(matches("feat/foo", "feat/**"));
        assert!(matches("feat/bar/baz", "feat/**"));
        assert!(matches("feat/a/b/c/d", "feat/**"));
    }

    #[test]
    fn test_matches_question_mark() {
        assert!(matches("v1", "v?"));
        assert!(matches("v2", "v?"));
        assert!(!matches("v10", "v?"));
    }

    #[test]
    fn test_matches_release() {
        assert!(matches("release/1.0", "release/*"));
        assert!(matches("release/2.0.0", "release/*"));
    }

    #[test]
    fn test_pattern_set_basic() {
        let set = PatternSet::new(&vec![".envrc".to_string()]).unwrap();

        assert!(set.is_match(".envrc"));
        assert!(!set.is_match("other.txt"));
    }

    #[test]
    fn test_pattern_set_multiple() {
        let set = PatternSet::new(&vec![
            ".envrc".to_string(),
            "*.local".to_string(),
            "config/**".to_string(),
        ])
        .unwrap();

        assert!(set.is_match(".envrc"));
        assert!(set.is_match("settings.local"));
        assert!(set.is_match("config/database.yml"));
        assert!(set.is_match("config/nested/deep.yml"));
        assert!(!set.is_match("src/main.rs"));
    }

    #[test]
    fn test_pattern_set_empty() {
        let set = PatternSet::empty();
        assert!(!set.is_match("anything"));
        assert!(set.is_empty());
    }

    #[test]
    fn test_pattern_set_is_match_path() {
        let set = PatternSet::new(&vec!["**/*.json".to_string()]).unwrap();

        assert!(set.is_match_path(Path::new("config.json")));
        assert!(set.is_match_path(Path::new("dir/settings.json")));
        assert!(!set.is_match_path(Path::new("config.yaml")));
    }
}
