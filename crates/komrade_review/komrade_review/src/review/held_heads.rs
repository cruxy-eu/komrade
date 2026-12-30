//! Which heads review's clones keep: the ones that a mark or a review names, that a change is at, and that someone may look at.

use std::collections::BTreeSet;

use komrade_kernel::Repository;

use super::{Output, Review};
use crate::gone::Found;
use crate::review::marking::AboutMark;
use crate::vocabulary::CommitId;

impl Review {
    /// Asks the clone of each repository which heads it keeps, once in a run, and not before review can tell which of its
    /// changes are gone.
    ///
    /// Once is enough, and is not when a mark is replaced: undoing sets the one from before again, which has to be there.
    pub(super) fn ask_for_held_heads(&mut self, found: &Found, outputs: &mut Vec<Output>) {
        let of_changes = self.changes.iter().map(|(change, _)| &change.repository);
        let of_marks = self.marks.keys().map(|change| &change.repository);
        let asks: BTreeSet<Repository> = of_changes
            .chain(of_marks)
            .filter(|repository| !self.heads_asked.contains(*repository))
            .filter(|repository| self.knows_what_to_keep(repository, found))
            .cloned()
            .collect();
        for repository in asks {
            self.heads_asked.insert(repository.clone());
            outputs.push(Output::ListHeads { repository });
        }
    }

    /// The clone of `repository` keeps `heads`. Those that nothing needs any more go.
    pub(super) fn heads_listed(
        &mut self,
        repository: Repository,
        heads: Vec<CommitId>,
        outputs: &mut Vec<Output>,
    ) {
        if !self.knows_what_to_keep(&repository, &self.found()) {
            // It did when it asked, and asks again when it does again.
            self.heads_asked.remove(&repository);
            return;
        }
        let needed = self.needed_heads(&repository);
        let mut heads = heads;
        heads.retain(|head| !needed.contains(head));
        if !heads.is_empty() {
            outputs.push(Output::LetGoOfHeads { repository, heads });
        }
    }

    fn knows_what_to_keep(&self, repository: &Repository, found: &Found) -> bool {
        found.can_tell(repository)
            && self.knows_marks_of(repository)
            && self.drafts.knows_heads_of(repository)
    }

    fn needed_heads(&self, repository: &Repository) -> BTreeSet<&CommitId> {
        let mut needed = BTreeSet::new();
        for (change, known) in self.changes.iter() {
            if change.repository == *repository {
                let pull_request = known.pull_request.as_ref();
                needed.extend(pull_request.map(|it| &it.head_commit));
                needed.extend(known.local.as_ref().map(|local| &local.commit));
            }
        }
        for (change, marks) in &self.marks {
            if change.repository == *repository {
                needed.extend(marks.read());
                needed.extend(marks.seen().map(|seen| &seen.head));
            }
        }
        for (change, asked) in &self.about_marks {
            if change.repository == *repository {
                needed.extend(asked.iter().filter_map(|(_, about)| match about {
                    AboutMark::Seen(seen) => Some(&seen.head),
                    AboutMark::Read { head, .. } => Some(head),
                    AboutMark::NotSeen | AboutMark::NotRead { .. } => None,
                }));
            }
        }
        needed.extend(self.drafts.heads_of(repository));
        // Also the ones that nobody follows any more and that are held for whoever comes back.
        for ((change, _), held) in &self.files {
            if change.repository == *repository {
                needed.extend(held.files.head());
            }
        }
        needed
    }
}
