//! The adoptions that I asked for in the menu of the worktrees that are not adopted, until each is answered and the
//! inbox lists its worktree as the workspace it became.

use std::collections::BTreeMap;

use komrade_review_api::{Adoption, Inbox};

use crate::arrange;

/// What came of adopting a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdoptionOutcome {
    /// It is a workspace.
    Adopted,
    /// It is a workspace, and the daemon warns of something that is not done yet.
    AdoptedWithWarning { warning: String },
    /// It is what it was. `reason` is why, in the words of the daemon, or why the daemon did not say.
    Refused { reason: String },
    /// Nobody was asked, because no daemon is followed: the worktree is selected as it is.
    OnlyShown,
}

/// What the window says of an adoption that did not go as I meant it, until I choose again or dismiss it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdoptionNotice {
    /// The worktree with its folders: `0.19/fix_retry`.
    pub worktree: String,
    pub says: AdoptionSays,
}

/// The two ways in which an adoption did not go as I meant it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdoptionSays {
    Refused { reason: String },
    Warned { warning: String },
}

/// One adoption that I asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    /// The worktree with its folders.
    worktree: String,
    progress: Progress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Progress {
    /// The daemon did not answer yet.
    Running,
    /// The daemon adopted it, and the inbox does not say so yet.
    Adopted,
}

/// The adoptions of one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Adoptions {
    /// By the row of the worktree.
    asked: BTreeMap<String, Asked>,
    /// The row that is selected once it is a workspace: the one I chose last, unless I selected another since.
    to_select: Option<String>,
    /// What is said of an adoption, with the row it is about.
    notice: Option<(String, AdoptionNotice)>,
}

impl Adoptions {
    /// I chose `worktree` of `row`. Returns whether that is new: one that is being adopted is not asked for again.
    pub(crate) fn ask(&mut self, row: &str, worktree: String) -> bool {
        if self.is_running(row) {
            return false;
        }
        let progress = Progress::Running;
        self.asked
            .insert(row.to_owned(), Asked { worktree, progress });
        self.to_select = Some(row.to_owned());
        self.notice = None;
        true
    }

    /// Takes in what came of adopting `row`. Returns the row to select at once, when it is only shown.
    pub(crate) fn answer(&mut self, row: &str, outcome: AdoptionOutcome) -> Option<String> {
        let mut asked = self.asked.remove(row)?;
        let says = match outcome {
            AdoptionOutcome::OnlyShown => return self.to_select.take_if(|it| it == row),
            AdoptionOutcome::Refused { reason } => {
                self.to_select.take_if(|it| it == row);
                Some(AdoptionSays::Refused { reason })
            }
            AdoptionOutcome::Adopted => None,
            AdoptionOutcome::AdoptedWithWarning { warning } => {
                Some(AdoptionSays::Warned { warning })
            }
        };
        if let Some(says) = &says {
            let worktree = asked.worktree.clone();
            let says = says.clone();
            self.notice = Some((row.to_owned(), AdoptionNotice { worktree, says }));
        }
        if !matches!(says, Some(AdoptionSays::Refused { .. })) {
            asked.progress = Progress::Adopted;
            self.asked.insert(row.to_owned(), asked);
        }
        None
    }

    /// Lets go of what `inbox` settles: an adoption that was answered and whose row is a workspace there, or is gone.
    /// Returns the row to select now.
    pub(crate) fn settle(&mut self, inbox: &Inbox) -> Option<String> {
        let state_of = |id: &str| {
            let mut rows = arrange::every_row(inbox);
            rows.find(|row| row.id == id).map(|row| row.adoption)
        };
        // The daemon may have done what it could not answer any more.
        self.notice.take_if(|(row, notice)| {
            matches!(notice.says, AdoptionSays::Refused { .. }) && state_of(row) == Some(None)
        });
        self.asked.retain(|row, asked| {
            asked.progress == Progress::Running || state_of(row) == Some(Some(Adoption::NotAdopted))
        });
        let row = self
            .to_select
            .take_if(|row| !self.asked.contains_key(row))?;
        (state_of(&row) == Some(None)).then_some(row)
    }

    /// I selected something else: no adoption takes the selection from there.
    pub(crate) fn leave_the_selection(&mut self) {
        self.to_select = None;
    }

    pub(crate) fn dismiss(&mut self) {
        self.notice = None;
    }

    pub(crate) fn is_running(&self, row: &str) -> bool {
        self.asked.contains_key(row)
    }

    pub(crate) fn notice(&self) -> Option<&AdoptionNotice> {
        self.notice.as_ref().map(|(_, notice)| notice)
    }
}
