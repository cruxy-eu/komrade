//! How much disk the build directories of the worktrees take, and which are to be measured next. Sans-IO.
//!
//! Measuring walks every build directory, so it is done only for what somebody follows, one worktree after
//! another. What was measured is kept after that: who follows next sees it at once, and what is there now soon after.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_control_api::{Revision, RunId, Snapshot};
use komrade_kernel::FactoryName;
use komrade_workspaces_api::{
    BuildDirectory, BuildSize, BuildSizeChange, BuildSizes, Contents, Tree,
};

/// What is known of the build directories in every factory, and, under no name, of those in none.
#[derive(Debug, Default)]
pub(crate) struct Sizes {
    factories: BTreeMap<Option<FactoryName>, OfFactory>,
    /// The worktrees that are still to be measured.
    due: BTreeSet<PathBuf>,
    /// The one that is being measured, and whether that began before it was cleaned.
    measuring: Option<(PathBuf, Measuring)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Measuring {
    AsItIs,
    /// It was cleaned meanwhile, so what comes back says nothing.
    Outdated,
}

/// Whether anybody looks at the build directories of a factory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Followed {
    BySomebody,
    #[default]
    ByNobody,
}

impl Followed {
    pub(crate) fn by(followers: usize) -> Self {
        if followers == 0 {
            Self::ByNobody
        } else {
            Self::BySomebody
        }
    }
}

#[derive(Debug, Default)]
struct OfFactory {
    is_in_tree: bool,
    followed: Followed,
    worktrees: BTreeSet<PathBuf>,
    sizes: BuildSizes,
    revision: Revision,
}

/// A change to publish: the factory it is of, its revision, and what it is.
pub(crate) type Published = (Option<FactoryName>, Revision, BuildSizeChange);

impl OfFactory {
    fn publish(&mut self, factory: &Option<FactoryName>, change: BuildSizeChange) -> Published {
        self.sizes.apply(change.clone());
        self.revision = self.revision.next();
        (factory.clone(), self.revision, change)
    }

    fn known(&self, path: &Path) -> Option<&[BuildDirectory]> {
        let mut known = self.sizes.worktrees.iter();
        known
            .find(|it| it.path == path)
            .map(|it| it.directories.as_slice())
    }
}

impl Sizes {
    /// Takes the worktrees that are in `tree` now. What went is published, and what came is measured when its factory
    /// is followed.
    pub(crate) fn listed(&mut self, tree: &Tree) -> Vec<Published> {
        let factories = tree.factories.iter();
        let mut now: BTreeMap<_, _> = factories
            .map(|factory| (Some(factory.name.clone()), worktrees_in(&factory.contents)))
            .collect();
        let outside = tree.outside.iter().map(|it| it.worktree.path.clone());
        now.insert(None, outside.collect());
        for name in now.keys() {
            self.factories.entry(name.clone()).or_default();
        }
        let mut published = Vec::new();
        for (name, known) in &mut self.factories {
            let worktrees = now.remove(name);
            known.is_in_tree = worktrees.is_some();
            let worktrees = worktrees.unwrap_or_default();
            for path in known.worktrees.difference(&worktrees) {
                self.due.remove(path);
            }
            if known.followed == Followed::BySomebody {
                self.due
                    .extend(worktrees.difference(&known.worktrees).cloned());
            }
            let sized = known.sizes.worktrees.iter().map(|it| it.path.clone());
            let gone: Vec<_> = sized.filter(|path| !worktrees.contains(path)).collect();
            known.worktrees = worktrees;
            for path in gone {
                published.push(known.publish(name, BuildSizeChange::Gone { path }));
            }
        }
        published
    }

    /// Takes who follows the build directories of `factory` now. The first who does has all of them measured.
    pub(crate) fn followed(&mut self, factory: &Option<FactoryName>, followed: Followed) {
        let Some(known) = self.factories.get_mut(factory) else {
            return;
        };
        match followed {
            Followed::BySomebody if known.followed == Followed::ByNobody => {
                self.due.extend(known.worktrees.iter().cloned());
            }
            Followed::BySomebody => {}
            Followed::ByNobody => self.due.retain(|path| !known.worktrees.contains(path)),
        }
        known.followed = followed;
    }

    /// Some time went by: all that somebody follows is measured again.
    pub(crate) fn measure_again(&mut self) {
        let factories = self.factories.values();
        for known in factories.filter(|it| it.followed == Followed::BySomebody) {
            self.due.extend(known.worktrees.iter().cloned());
        }
    }

    /// The worktree to measure now, when there is one and none is being measured. It is [`measured`](Self::measured)
    /// next.
    pub(crate) fn next(&mut self) -> Option<PathBuf> {
        if self.measuring.is_some() {
            return None;
        }
        let path = self.due.pop_first()?;
        self.measuring = Some((path.clone(), Measuring::AsItIs));
        Some(path)
    }

    /// Takes what the build directories of the worktree at `path` take, or none when that could not be measured.
    pub(crate) fn measured(
        &mut self,
        path: &Path,
        directories: Option<Vec<BuildDirectory>>,
    ) -> Vec<Published> {
        let was = self.measuring.take().map(|(_, how)| how);
        if was == Some(Measuring::Outdated) {
            return Vec::new();
        }
        self.take(path, directories.as_deref())
    }

    /// The build directories of the worktree at `path` were cleaned, all or some: it is measured again when somebody
    /// follows it, and what was known of it is not true any more.
    pub(crate) fn cleaned(&mut self, path: &Path) -> Vec<Published> {
        if let Some((measuring, how)) = &mut self.measuring
            && measuring == path
        {
            *how = Measuring::Outdated;
        }
        let is_followed = self
            .factories
            .values()
            .any(|it| it.followed == Followed::BySomebody && it.worktrees.contains(path));
        if is_followed {
            self.due.insert(path.into());
            return Vec::new();
        }
        self.take(path, None)
    }

    fn take(&mut self, path: &Path, directories: Option<&[BuildDirectory]>) -> Vec<Published> {
        let mut published = Vec::new();
        for (name, known) in &mut self.factories {
            if !known.worktrees.contains(path) || known.known(path) == directories {
                continue;
            }
            let path = path.to_path_buf();
            let change = match directories {
                Some(directories) => BuildSizeChange::Measured(BuildSize {
                    path,
                    bytes: directories.iter().map(|it| it.bytes).sum(),
                    directories: directories.to_vec(),
                }),
                None => BuildSizeChange::Gone { path },
            };
            published.push(known.publish(name, change));
        }
        published
    }

    /// The build directories of `factory` as they are known now. None when the tree has no such factory.
    pub(crate) fn snapshot(
        &self,
        factory: &Option<FactoryName>,
        run: RunId,
    ) -> Option<Snapshot<BuildSizes>> {
        let known = self.factories.get(factory).filter(|it| it.is_in_tree)?;
        Some(Snapshot {
            run,
            revision: known.revision,
            state: known.sizes.clone(),
        })
    }
}

/// The worktrees in `contents`, of a workspace and discovered.
pub(crate) fn worktrees_in(contents: &Contents) -> BTreeSet<PathBuf> {
    let mut worktrees = BTreeSet::new();
    let mut rest = vec![contents];
    while let Some(contents) = rest.pop() {
        let of_workspaces = contents.workspaces.iter().flat_map(|it| &it.worktrees);
        let discovered = contents.discovered.iter().map(|it| &it.worktree);
        worktrees.extend(of_workspaces.chain(discovered).map(|it| it.path.clone()));
        rest.extend(contents.folders.iter().map(|folder| &folder.contents));
    }
    worktrees
}

#[cfg(test)]
mod tests {
    use komrade_workspaces_api::{Discovered, FactoryStatus, FactoryTree, Worktree, WorktreeKind};

    use super::*;

    const MAIN: &str = "/git/kp/main";
    const AUTHZ: &str = "/git/kp/authz";

    fn kp() -> Option<FactoryName> {
        Some(FactoryName::new("kp").expect("a factory name"))
    }

    fn target(bytes: u64) -> Option<Vec<BuildDirectory>> {
        let path = "target".into();
        Some(vec![BuildDirectory { path, bytes }])
    }

    fn tree(paths: &[&str]) -> Tree {
        let discovered = paths.iter().map(|path| Discovered {
            worktree: Worktree {
                path: path.into(),
                kind: WorktreeKind::Clone,
                repository: None,
                branch: None,
            },
            proposed: None,
        });
        Tree {
            factories: vec![FactoryTree {
                name: kp().expect("a name"),
                status: FactoryStatus::Ready,
                contents: Contents {
                    discovered: discovered.collect(),
                    ..Contents::default()
                },
            }],
            ..Tree::default()
        }
    }

    fn sizes(sizes: &Sizes) -> Vec<(String, u64)> {
        let run = RunId::from_random_bits(7);
        let snapshot = sizes.snapshot(&kp(), run).expect("it is in the tree");
        let each = snapshot.state.worktrees.into_iter();
        each.map(|it| (it.path.display().to_string(), it.bytes))
            .collect()
    }

    #[test]
    fn nothing_is_measured_while_nobody_follows() {
        let mut known = Sizes::default();
        known.listed(&tree(&[MAIN, AUTHZ]));
        known.measure_again();
        assert_eq!(known.next(), None);

        known.followed(&kp(), Followed::BySomebody);
        let first = known.next().expect("one is measured");
        assert_eq!(known.next(), None, "one after another");
        assert_eq!(known.measured(&first, target(5)).len(), 1);
        known.followed(&kp(), Followed::ByNobody);

        assert_eq!(known.next(), None);
        assert_eq!(sizes(&known), [(AUTHZ.to_owned(), 5)]);
    }

    #[test]
    fn a_worktree_that_was_cleaned_is_measured_again_and_one_that_went_is_gone() {
        let mut known = Sizes::default();
        known.listed(&tree(&[MAIN]));
        known.followed(&kp(), Followed::BySomebody);
        let main = known.next().expect("one is measured");
        known.cleaned(&main);
        let before_it_was_cleaned = known.measured(&main, target(5));
        let again = known.next();
        known.measured(&main, target(0));
        let the_same = known.measured(&main, target(0));

        assert_eq!(before_it_was_cleaned, []);
        assert_eq!(again, Some(main.clone()));
        assert_eq!(the_same, []);
        assert_eq!(sizes(&known), [(MAIN.to_owned(), 0)]);

        let gone = known.listed(&tree(&[AUTHZ]));
        assert!(matches!(
            gone.as_slice(),
            [(_, _, BuildSizeChange::Gone { path })] if *path == main
        ));
        assert_eq!(known.next().as_deref(), Some(Path::new(AUTHZ)));
        known.listed(&Tree::default());
        let run = RunId::from_random_bits(7);
        assert_eq!(known.snapshot(&kp(), run), None);
    }
}
