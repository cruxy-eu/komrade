//! The diff that a review was made on, which outlives the clones it was read from.

use std::fmt;

use crate::files::FilesAtHead;
use crate::vocabulary::DiffState;

/// A diff that a review refers to: the patch of each file, in the order of the diff.
///
/// It is an aggregate root, named by the hash of what it holds, and [`DiffStore`](crate::DiffStore) keeps it. So it never
/// changes, and the same diff is one root, whichever reviews name it.
#[ddd::aggregate]
#[derive(Clone, PartialEq, Eq)]
pub struct KeptDiff {
    state: DiffState,
    patches: Vec<String>,
}

/// Why patches are not the diff of a [`KeptDiff`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeptDiffError {
    /// They were changed since, or are those of another diff.
    #[error("the patches are not those of the diff `{state}`")]
    AnotherDiff { state: DiffState },
}

impl KeptDiff {
    /// The diff that `patches` are, one for each file, as git writes them.
    pub fn new(patches: Vec<String>) -> Self {
        Self {
            state: DiffState::of(&patches),
            patches,
        }
    }

    /// The diff `state`, whose patches were kept as `patches`.
    ///
    /// # Errors
    ///
    /// A [`KeptDiffError`] when they are those of another one.
    pub fn from_parts(state: DiffState, patches: Vec<String>) -> Result<Self, KeptDiffError> {
        let diff = Self::new(patches);
        match diff.state == state {
            true => Ok(diff),
            false => Err(KeptDiffError::AnotherDiff { state }),
        }
    }

    /// The diff of `files`.
    pub(crate) fn of(files: &FilesAtHead) -> Self {
        Self::new(files.files.iter().map(|it| it.patch.clone()).collect())
    }

    /// The hash of what it holds, which names it.
    pub fn state(&self) -> &DiffState {
        &self.state
    }

    pub fn patches(&self) -> &[String] {
        &self.patches
    }
}

/// Without the patches: they are what somebody wrote.
impl fmt::Debug for KeptDiff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeptDiff")
            .field("state", &self.state)
            .field("files", &self.patches.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(patches: &[&str]) -> KeptDiff {
        KeptDiff::new(patches.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn the_same_patches_are_the_same_diff_and_any_other_is_another_one() {
        let one = diff(&["a\n", "b\n"]);
        assert_eq!(one.state(), diff(&["a\n", "b\n"]).state());
        for other in [
            &["a\n"][..],
            &["b\n", "a\n"],
            &["a\nb\n"],
            &["a\n", "b"],
            &[],
        ] {
            assert_ne!(one.state(), diff(other).state(), "{other:?}");
        }
    }

    /// A patch is text, so bytes that are no UTF-8 are lost in it. Its `index` line names both files all the same.
    #[test]
    fn two_diffs_that_differ_in_bytes_that_are_no_text_are_two() {
        let with = |blob: &str| {
            format!(
                "diff --git a/a b/a\nindex 1111111..{blob} 100644\n@@ -1 +1 @@\n-a\n+\u{fffd}\n"
            )
        };
        let (one, other) = (with("2222222"), with("3333333"));
        assert_ne!(diff(&[&one]).state(), diff(&[&other]).state());
    }

    #[test]
    fn the_name_of_a_diff_stays_the_same_in_every_build() {
        let state = "b531489b8812d22ca920a4ef43a3c37fd882c37375cfbb2f49d2434510c20fb2";
        assert_eq!(diff(&["a\n", "b\n"]).state().as_str(), state);
    }

    #[test]
    fn patches_that_were_changed_since_are_not_the_diff() {
        let kept = diff(&["a\n"]);
        let state = kept.state().clone();
        let patches = kept.patches().to_vec();
        assert_eq!(KeptDiff::from_parts(state.clone(), patches), Ok(kept));
        let damaged = KeptDiff::from_parts(state.clone(), vec!["A\n".to_owned()]);
        assert_eq!(damaged, Err(KeptDiffError::AnotherDiff { state }));
    }

    #[test]
    fn what_somebody_wrote_is_not_in_its_debug() {
        assert!(!format!("{:?}", diff(&["+a secret\n"])).contains("secret"));
    }
}
