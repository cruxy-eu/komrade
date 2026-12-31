//! The adoptions that I asked for on the page of the worktrees that are not adopted, until each is answered and the
//! inbox lists its worktree as the workspace it became.

use std::collections::{BTreeMap, BTreeSet};

use komrade_hq_shell::{Timestamp, Toast, ToastSubject};
use komrade_review_api::{Adoption, Inbox};

use crate::homes::{NotKnown, Settling};
use crate::{arrange, words};

/// What came of adopting a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdoptionOutcome {
    /// It is a workspace.
    Adopted,
    /// It is a workspace, and the daemon warns of something that is not done yet.
    AdoptedWithWarning { warning: String },
    /// It is what it was. `reason` is why, in the words of the daemon, or why the daemon was not asked.
    Refused { reason: String },
    /// No answer came, so it may be a workspace, or become one still.
    NotKnown { reason: String },
    /// It is what it was, because its name is taken, which `reason` says in the words of the daemon: another name can
    /// be chosen on the command line.
    NameTaken { reason: String },
    /// Nobody was asked, because no daemon is followed: the worktree is selected as it is.
    OnlyShown,
}

/// One adoption that I asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    /// The worktree with its folders.
    worktree: String,
    /// Its directory on the daemon's machine.
    directory: String,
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
    /// The rows of the worktrees of which a toast says that they were not adopted, or that nobody knows.
    refused: BTreeSet<String>,
    /// Those of `refused` that nobody knows of.
    not_known: NotKnown<String>,
}

/// What an answer to an adoption leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answered {
    /// Select this row at once.
    Select(String),
    Say(Toast),
    /// The inbox says the rest.
    Nothing,
}

/// What an inbox settles.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Settled {
    /// The row to select now.
    pub(crate) select: Option<String>,
    /// The refusals that are over: their worktrees were adopted after all, or are gone and nobody knew.
    pub(crate) unsay: Vec<ToastSubject>,
}

/// What names the toast about adopting the worktree of `row`.
fn subject(row: &str) -> ToastSubject {
    ToastSubject::new(format!("adoption:{row}"))
}

impl Adoptions {
    /// Whether nobody adopts the worktree of `row` yet: one that is being adopted is not asked for again.
    pub(crate) fn may_ask(&self, row: &str) -> bool {
        !self.is_running(row)
    }

    /// I chose `worktree` of `row`, which is at `directory`. Returns the refusal of before that is over now.
    pub(crate) fn ask(
        &mut self,
        row: &str,
        worktree: String,
        directory: String,
    ) -> Option<ToastSubject> {
        let asked = Asked {
            worktree,
            directory,
            progress: Progress::Running,
        };
        self.asked.insert(row.to_owned(), asked);
        self.to_select = Some(row.to_owned());
        self.not_known.forget(&row.to_owned());
        self.refused.remove(row).then(|| subject(row))
    }

    /// Takes in what came of adopting `row`.
    pub(crate) fn answer(&mut self, row: &str, outcome: AdoptionOutcome) -> Answered {
        let Some(asked) = self.asked.get_mut(row) else {
            return Answered::Nothing;
        };
        let said = match &outcome {
            AdoptionOutcome::Adopted => {
                asked.progress = Progress::Adopted;
                return Answered::Nothing;
            }
            AdoptionOutcome::AdoptedWithWarning { warning } => {
                asked.progress = Progress::Adopted;
                return Answered::Say(words::adopted_with_warning(
                    subject(row),
                    &asked.worktree,
                    warning,
                ));
            }
            AdoptionOutcome::Refused { reason } => Some(words::not_adopted_because(
                subject(row),
                &asked.worktree,
                reason,
            )),
            AdoptionOutcome::NotKnown { reason } => {
                self.not_known.insert(row.to_owned());
                Some(words::may_be_adopted(subject(row), &asked.worktree, reason))
            }
            AdoptionOutcome::NameTaken { reason } => Some(words::name_taken(
                subject(row),
                &asked.worktree,
                &asked.directory,
                reason,
            )),
            AdoptionOutcome::OnlyShown => None,
        };
        self.asked.remove(row);
        let selects = self.to_select.take_if(|it| it == row);
        match (said, selects) {
            (Some(toast), _) => {
                self.refused.insert(row.to_owned());
                Answered::Say(toast)
            }
            (None, Some(row)) => Answered::Select(row),
            (None, None) => Answered::Nothing,
        }
    }

    /// Lets go of what `inbox` settles: an adoption that was answered and whose row is a workspace there, or is gone,
    /// and a refusal whose row is a workspace. That nobody knows is over with the row too.
    pub(crate) fn settle(&mut self, inbox: &Inbox, settling: &Settling, now: Timestamp) -> Settled {
        if self.asked.is_empty() && self.refused.is_empty() && self.to_select.is_none() {
            return Settled::default();
        }
        let row_of = |id: &str| arrange::every_row(inbox).find(|row| row.id == id);
        let not_adopted =
            |row: &str| row_of(row).is_some_and(|row| row.adoption == Some(Adoption::NotAdopted));
        // A worktree that is in no project any more, because its project was removed, is no workspace: only a row of a
        // project has a full title.
        let is_workspace = |row: &str| {
            row_of(row).is_some_and(|row| row.adoption.is_none() && row.full_title.is_some())
        };
        // The daemon may have done what it could not answer any more, or I did it on the command line.
        let has_a_row = |row: &String| row_of(row).is_some();
        let gone = self.not_known.follow(has_a_row, settling, now);
        let is_over = |row: &String| is_workspace(row) || gone.contains(row);
        let over: Vec<_> = self.refused.extract_if(.., |row| is_over(row)).collect();
        for row in &over {
            self.not_known.forget(row);
        }
        let unsay = over.iter().map(|row| subject(row)).collect();
        self.asked
            .retain(|row, asked| asked.progress == Progress::Running || not_adopted(row));
        let row = self.to_select.take_if(|row| !self.asked.contains_key(row));
        Settled {
            select: row.filter(|row| is_workspace(row)),
            unsay,
        }
    }

    /// When the first of those that nobody knows of is gone with its row.
    pub(crate) fn wakes_at(&self, settling: &Settling) -> Option<Timestamp> {
        self.not_known.wakes_at(settling)
    }

    /// Whether an adoption selects its row once that is a workspace.
    pub(crate) fn are_to_select(&self) -> bool {
        self.to_select.is_some()
    }

    /// I selected something else, or type somewhere: no adoption takes the selection from there.
    pub(crate) fn leave_the_selection(&mut self) {
        self.to_select = None;
    }

    pub(crate) fn is_running(&self, row: &str) -> bool {
        self.asked.contains_key(row)
    }
}
