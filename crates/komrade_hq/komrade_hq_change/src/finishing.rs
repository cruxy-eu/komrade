//! Finishing a review of a change: the strip under the code, with its three verdicts and the words that go with one.
//!
//! What I decide is kept for each change, so the strip can close and come back with my words. Review is asked in the queue
//! of what I [write on the code](crate::drafting), so a stamp that I set just before is of the review.

use std::collections::BTreeMap;

use komrade_hq_shell::ChangeRef;
use komrade_kernel::Address;
use komrade_review_api::{Given, LastVerdict, ReadState, Verdict, Words, WrittenText};

use crate::drafting::NotWritten;
use crate::view::Missing;
use crate::words::not_written;

pub mod words;

/// Something I do in the strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinishingCommand {
    /// Open it for the change that I am at.
    Open,
    /// Choose this verdict, and go to the words.
    Choose { verdict: Verdict },
    /// The field for the words has `words` now.
    WordsTyped { words: WrittenText },
    /// Go from the words back to the verdicts.
    LeaveWords,
    /// Close it. My words are there when it opens again.
    Close,
    /// Finish the review with the verdict that I chose, or ask once more when it is not known whether it was kept.
    Finish,
    /// Show the change as it is now, and not as it was when the strip opened.
    ShowNewer,
    /// A key that does nothing there, and nothing elsewhere either.
    Nothing,
}

impl FinishingCommand {
    /// Whether I type with it.
    pub(crate) fn is_typing(&self) -> bool {
        match self {
            Self::WordsTyped { .. } => true,
            Self::Open
            | Self::Choose { .. }
            | Self::LeaveWords
            | Self::Close
            | Self::Finish
            | Self::ShowNewer
            | Self::Nothing => false,
        }
    }

    /// Whether nobody does it who types on without looking.
    pub(crate) fn says_that_i_look(&self) -> bool {
        match self {
            Self::WordsTyped { .. } | Self::Nothing => false,
            Self::Open
            | Self::Choose { .. }
            | Self::LeaveWords
            | Self::Close
            | Self::Finish
            | Self::ShowNewer => true,
        }
    }
}

/// Finish the review of `change`, on the commits that I had on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finish {
    pub change: ChangeRef,
    /// What tells it from every other one of this window. Asked again it is the same, with the same of all the rest, and
    /// makes no second review.
    pub request: u64,
    pub verdict: Verdict,
    pub words: Option<Words>,
    pub head: String,
    /// The commit that `head` is compared with.
    pub base: String,
}

/// The strip as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishingView {
    pub change: ChangeRef,
    /// What its repository is called among several.
    pub repository: Option<String>,
    /// My verdict from before. This one takes its place.
    pub before: Option<LastVerdict>,
    pub moved_on: Option<MovedOn>,
    pub along: Along,
    pub words: WrittenText,
    pub stage: FinishingStage,
}

/// How far I am with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinishingStage {
    /// The keys are at the verdicts.
    Choosing {
        chosen: Option<Verdict>,
        /// Why the last try kept nothing.
        refused: Option<String>,
    },
    /// The keys are in the field for my words, whose key is `field`.
    Writing {
        verdict: Verdict,
        field: u64,
    },
    OnItsWay {
        verdict: Verdict,
    },
    /// Nobody said whether it was kept.
    NotKnown {
        verdict: Verdict,
        /// The commit that the review is of. Newer code may be on the screen by now.
        head: String,
        reason: String,
    },
}

impl FinishingStage {
    /// The verdict that I chose.
    pub fn verdict(&self) -> Option<Verdict> {
        match self {
            Self::Choosing { chosen, .. } => *chosen,
            Self::Writing { verdict, .. }
            | Self::OnItsWay { verdict }
            | Self::NotKnown { verdict, .. } => Some(*verdict),
        }
    }
}

/// How the change moved on while the strip was open. The code stays as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovedOn {
    Commits {
        count: u32,
    },
    /// It is not known by how many commits.
    Somehow,
    /// Its files cannot be shown now, and why. It may be at the same commit still.
    CannotBeShown {
        why: Missing,
    },
}

/// What of mine goes along with the review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Along {
    Nothing,
    /// Review did not say yet what I wrote, or did not answer the last of it.
    NotKnownYet,
    Stamps {
        count: usize,
        to: Address,
    },
    /// No workspace has the change, so they stay.
    Nobody {
        count: usize,
    },
}

/// The reviews of a window that are not finished.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Finishing {
    open: Option<Open>,
    drafts: BTreeMap<ChangeRef, Draft>,
    /// How many requests this window made.
    requests: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Open {
    change: ChangeRef,
    read: ReadThen,
}

/// How far I had read the change as its code came on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadThen {
    /// Up to the commit on the screen, so what is unread later came after it.
    UpToHere,
    NotKnown,
}

impl ReadThen {
    fn of(state: Option<ReadState>) -> Self {
        match state {
            Some(ReadState::Read) => Self::UpToHere,
            Some(ReadState::Unread { .. }) | None => Self::NotKnown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Draft {
    words: WrittenText,
    stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    Decides {
        chosen: Chosen,
        refused: Option<String>,
    },
    OnItsWay(Finish),
    /// Review may have it. Anything but the same again could make a second review.
    NotKnown {
        finish: Finish,
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    Nothing,
    Verdict { verdict: Verdict, keys: KeysAt },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeysAt {
    TheVerdicts,
    TheWords { field: u64 },
}

/// Where I hear what came of a review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeardIn {
    /// The strip is open, and says it.
    TheStrip,
    Elsewhere,
}

impl Draft {
    fn new() -> Self {
        Self {
            words: WrittenText::new(""),
            stage: Stage::to_choose(),
        }
    }
}

impl Stage {
    fn to_choose() -> Self {
        Self::Decides {
            chosen: Chosen::Nothing,
            refused: None,
        }
    }
}

impl Finishing {
    /// Opens the strip for `change`, with which I stand as `state` says.
    pub(crate) fn open(&mut self, change: ChangeRef, state: Option<ReadState>) {
        if self.change() == Some(&change) {
            return;
        }
        self.close();
        self.drafts.entry(change.clone()).or_insert_with(Draft::new);
        self.open = Some(Open {
            change,
            read: ReadThen::of(state),
        });
    }

    /// Closes it. My words stay, and what is on its way goes on.
    pub(crate) fn close(&mut self) {
        let Some(Open { change, .. }) = self.open.take() else {
            return;
        };
        let Some(draft) = self.drafts.get_mut(&change) else {
            return;
        };
        match &mut draft.stage {
            Stage::Decides { chosen, .. } => *chosen = Chosen::Nothing,
            Stage::OnItsWay(_) | Stage::NotKnown { .. } => return,
        }
        if draft.words.as_str().trim().is_empty() {
            self.drafts.remove(&change);
        }
    }

    /// The change that it is open for.
    pub(crate) fn change(&self) -> Option<&ChangeRef> {
        self.open.as_ref().map(|it| &it.change)
    }

    /// The code on the screen is another one now, with which I stand as `state` says.
    pub(crate) fn shows_newer(&mut self, state: Option<ReadState>) {
        if let Some(open) = &mut self.open {
            open.read = ReadThen::of(state);
        }
    }

    fn draft(&self) -> Option<&Draft> {
        self.drafts.get(self.change()?)
    }

    fn draft_mut(&mut self) -> Option<&mut Draft> {
        self.drafts.get_mut(&self.open.as_ref()?.change)
    }

    /// The key of the field for the words, while the keys are in it.
    pub(crate) fn field(&self) -> Option<u64> {
        match self.draft()?.stage {
            Stage::Decides {
                chosen:
                    Chosen::Verdict {
                        keys: KeysAt::TheWords { field },
                        ..
                    },
                ..
            } => Some(field),
            Stage::Decides { .. } | Stage::OnItsWay(_) | Stage::NotKnown { .. } => None,
        }
    }

    /// Chooses `verdict`, and goes to the words, whose field has the key `field`. What was asked for does not change any more.
    pub(crate) fn choose(&mut self, verdict: Verdict, field: u64) {
        let Some(draft) = self.draft_mut() else {
            return;
        };
        match &mut draft.stage {
            Stage::Decides { chosen, refused } => {
                *chosen = Chosen::Verdict {
                    verdict,
                    keys: KeysAt::TheWords { field },
                };
                *refused = None;
            }
            Stage::OnItsWay(_) | Stage::NotKnown { .. } => {}
        }
    }

    pub(crate) fn words_typed(&mut self, words: WrittenText) {
        if self.field().is_none() {
            return;
        }
        if let Some(draft) = self.draft_mut() {
            draft.words = words;
        }
    }

    pub(crate) fn leave_the_words(&mut self) {
        let Some(draft) = self.draft_mut() else {
            return;
        };
        match &mut draft.stage {
            Stage::Decides {
                chosen: Chosen::Verdict { keys, .. },
                ..
            } => *keys = KeysAt::TheVerdicts,
            Stage::Decides {
                chosen: Chosen::Nothing,
                ..
            }
            | Stage::OnItsWay(_)
            | Stage::NotKnown { .. } => {}
        }
    }

    /// What review is to be asked for, when I finish the review of what is on the screen: `head`, compared with `base`.
    /// None before I chose a verdict, and while it is on its way.
    pub(crate) fn finish(&mut self, head: &str, base: &str) -> Option<Finish> {
        let change = self.change()?.clone();
        let draft = self.drafts.get_mut(&change)?;
        let finish = match &draft.stage {
            Stage::Decides {
                chosen: Chosen::Verdict { verdict, .. },
                ..
            } => {
                self.requests += 1;
                let words = draft.words.as_str().trim();
                Finish {
                    change,
                    request: self.requests,
                    verdict: *verdict,
                    words: (!words.is_empty()).then(|| Words {
                        text: WrittenText::new(words),
                        given: Given::Typed,
                    }),
                    head: head.to_owned(),
                    base: base.to_owned(),
                }
            }
            Stage::NotKnown { finish, .. } => finish.clone(),
            Stage::Decides {
                chosen: Chosen::Nothing,
                ..
            }
            | Stage::OnItsWay(_) => return None,
        };
        draft.stage = Stage::OnItsWay(finish.clone());
        Some(finish)
    }

    /// The review of `change` is kept, so nothing is left of it here.
    pub(crate) fn was_kept(&mut self, change: &ChangeRef) {
        self.drafts.remove(change);
        self.open.take_if(|it| it.change == *change);
    }

    /// The review that `finish` asked for was not kept, or that is not known: `why`. Says where I hear it.
    pub(crate) fn was_not_kept(&mut self, finish: Finish, why: &NotWritten) -> HeardIn {
        let reason = not_written(why);
        let change = finish.change.clone();
        let is_open = self.change() == Some(&change);
        let verdict = finish.verdict;
        let stage = match why {
            NotWritten::Refused(_) => Stage::Decides {
                chosen: match is_open {
                    true => Chosen::Verdict {
                        verdict,
                        keys: KeysAt::TheVerdicts,
                    },
                    false => Chosen::Nothing,
                },
                refused: Some(reason),
            },
            NotWritten::NotAnswered { .. } => Stage::NotKnown { finish, reason },
        };
        self.drafts.entry(change).or_insert_with(Draft::new).stage = stage;
        match is_open {
            true => HeardIn::TheStrip,
            false => HeardIn::Elsewhere,
        }
    }

    /// The strip, while it is open. `state` is how I stand with its change now, and `newer` whether other code of it waits.
    pub(crate) fn view(
        &self,
        (repository, before): (Option<String>, Option<LastVerdict>),
        (newer, state): (Newer, Option<ReadState>),
        along: Along,
    ) -> Option<FinishingView> {
        let open = self.open.as_ref()?;
        let draft = self.draft()?;
        let moved_on = match newer {
            Newer::Nothing => None,
            Newer::CannotBeShown { why } => Some(MovedOn::CannotBeShown { why }),
            Newer::Waits => Some(match (open.read, state) {
                (ReadThen::UpToHere, Some(ReadState::Unread { new: Some(count) })) => {
                    MovedOn::Commits { count }
                }
                (ReadThen::UpToHere | ReadThen::NotKnown, _) => MovedOn::Somehow,
            }),
        };
        Some(FinishingView {
            change: open.change.clone(),
            repository,
            before,
            moved_on,
            along,
            words: draft.words.clone(),
            stage: match &draft.stage {
                Stage::Decides { chosen, refused } => match *chosen {
                    Chosen::Verdict {
                        verdict,
                        keys: KeysAt::TheWords { field },
                    } => FinishingStage::Writing { verdict, field },
                    Chosen::Verdict {
                        verdict,
                        keys: KeysAt::TheVerdicts,
                    } => FinishingStage::Choosing {
                        chosen: Some(verdict),
                        refused: refused.clone(),
                    },
                    Chosen::Nothing => FinishingStage::Choosing {
                        chosen: None,
                        refused: refused.clone(),
                    },
                },
                Stage::OnItsWay(finish) => FinishingStage::OnItsWay {
                    verdict: finish.verdict,
                },
                Stage::NotKnown { finish, reason } => FinishingStage::NotKnown {
                    verdict: finish.verdict,
                    head: finish.head.clone(),
                    reason: reason.clone(),
                },
            },
        })
    }
}

/// Whether other code of a change is there than the one on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Newer {
    Nothing,
    Waits,
    /// It has none that can be shown.
    CannotBeShown {
        why: Missing,
    },
}
