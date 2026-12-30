//! What I do with the stamps, on its way to review one after the other.
//!
//! A key may follow another before review answered the first: `R` and then `C`. What the second does depends on what the
//! first left there, so each waits for the answer to the one before it, and is worked out then.

use std::collections::VecDeque;

use komrade_hq_shell::{ChangeRef, FilePath};
use komrade_review_api::{
    AddComment, ChangeComment, Changed, DeleteComment, DraftError, Given, NamedThread, Place,
    ResolveThread, Says, Sits, StampKind, Thread, ThreadNow, Threads, Words, WrittenText,
};

use crate::stamps::{self, Standing};

/// What review is asked to do with what I write on the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write {
    Add(AddComment),
    Change(ChangeComment),
    Delete(DeleteComment),
    Resolve(ResolveThread),
}

/// What review did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrote {
    /// The thread, and the one of its place as it was before.
    Changed(Box<Changed>),
    /// The comment went.
    Deleted(Box<Thread>),
    Resolved(Box<Thread>),
}

/// Why nothing was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotWritten {
    /// Review says why.
    Refused(DraftError),
    /// Review gave no answer.
    NotAnswered { reason: String },
}

/// A place of the code, at the head that I had on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spot {
    pub(crate) change: ChangeRef,
    pub(crate) head: String,
    pub(crate) path: FilePath,
    pub(crate) place: Place,
}

/// What I want done at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Does {
    Stamp(StampKind),
    /// Say this next to the stamp, or alone.
    Say(WrittenText),
    /// Say no words any more.
    SayNothing,
    TakeOff,
}

/// Something I did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Intent {
    pub(crate) at: Spot,
    pub(crate) does: Does,
}

/// What the state does after a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Ask(Write),
    /// What stands there is on its way, so nothing was done.
    IsOnItsWay(Intent),
    /// Nothing was done, and review was not asked: it would say this.
    Refused {
        does: Does,
        error: DraftError,
    },
    /// Nothing is on exactly this place to take off, and something is on a part of it, or on more.
    IsElsewhere,
}

/// What I wrote on the code of a change, as its stream says it.
///
/// An answer of review says it a moment earlier, and what I do next needs that. But the stream may have said something
/// later than an answer that comes after it, so then the answer counts for what I do next alone, and is never shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Heard {
    threads: Threads,
    /// How often the stream said it.
    times: u64,
    /// The threads with the answers that came after the stream had said something, until it says more.
    with_answers: Option<Threads>,
}

impl Heard {
    /// The stream says `threads`.
    pub(crate) fn hear(&mut self, threads: Threads) {
        self.threads = threads;
        self.times += 1;
        self.with_answers = None;
    }

    /// What the window shows.
    pub(crate) fn shown(&self) -> &Threads {
        &self.threads
    }

    /// What I do next is worked out from this.
    pub(crate) fn latest(&self) -> &Threads {
        self.with_answers.as_ref().unwrap_or(&self.threads)
    }

    /// Review did `wrote` at what `asked` names.
    pub(crate) fn answered(&mut self, asked: &Asked, wrote: Wrote) {
        let at = &asked.intent.at;
        if self.times != asked.heard {
            let latest = self
                .with_answers
                .get_or_insert_with(|| self.threads.clone());
            lay_in(latest, at, wrote);
            return;
        }
        if let Some(latest) = &mut self.with_answers {
            lay_in(latest, at, wrote.clone());
        }
        lay_in(&mut self.threads, at, wrote);
    }
}

/// What review was asked for and has not answered yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) intent: Intent,
    /// How often the stream had said what is on the change by then.
    heard: u64,
}

/// What I did that review has not answered yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Drafting {
    asked: Option<Asked>,
    waiting: VecDeque<Intent>,
}

impl Drafting {
    pub(crate) fn push(&mut self, intent: Intent) {
        self.waiting.push_back(intent);
    }

    /// Goes on with what waits, as far as review is asked nothing. `heard` is what the stream
    /// of a change said, with the head that its files are of.
    pub(crate) fn go_on<'a>(
        &mut self,
        heard: impl Fn(&ChangeRef) -> Option<(&'a Heard, Option<&'a str>)>,
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        while self.asked.is_none()
            && let Some(intent) = self.waiting.pop_front()
        {
            let (heard, now) = heard(&intent.at.change).unzip();
            if let Some(now) = now.flatten()
                && let Some(refused) = intent.is_of_another_head(now)
            {
                steps.push(refused);
                continue;
            }
            let step = intent.comes(heard.map_or(&Threads::Loading, Heard::latest));
            if let Some(Step::Ask(_)) = &step {
                let heard = heard.map_or(0, |it| it.times);
                self.asked = Some(Asked { intent, heard });
            }
            steps.extend(step);
        }
        steps
    }

    /// Review answered: what it was asked for.
    pub(crate) fn answered(&mut self) -> Option<Asked> {
        self.asked.take()
    }

    /// What my words on `at` will be once all this is done, when one of them is about those.
    pub(crate) fn words_at(&self, at: &Spot) -> Option<Option<&WrittenText>> {
        let asked = self.asked.iter().map(|it| &it.intent);
        let mut last_first = self.waiting.iter().rev().chain(asked);
        last_first.find_map(|intent| match &intent.does {
            _ if intent.at != *at => None,
            Does::Say(words) => Some(Some(words)),
            Does::SayNothing | Does::TakeOff => Some(None),
            Does::Stamp(_) => None,
        })
    }
}

impl Intent {
    /// Whether it waited until the change had another head. Review looks at the head of what I add alone, so what is to go
    /// from a place could be another stamp by now.
    fn is_of_another_head(&self, now: &str) -> Option<Step> {
        let goes = match &self.does {
            Does::SayNothing | Does::TakeOff => true,
            Does::Stamp(_) | Does::Say(_) => false,
        };
        (goes && self.at.head != now).then(|| Step::Refused {
            does: self.does.clone(),
            error: DraftError::AnotherHead {
                head: self.at.head.clone(),
                now: now.to_owned(),
            },
        })
    }

    /// What comes of it now that its turn is there. Nothing, when what it would do is so already.
    fn comes(&self, threads: &Threads) -> Option<Step> {
        let Spot {
            change,
            head,
            path,
            place,
        } = &self.at;
        let (repository, branch) = (change.repository.clone(), change.branch.clone());
        let standing = Standing::at(threads, path, place);
        // Review keeps what a comment on the same place says besides.
        let add = |says: Says| {
            Some(Step::Ask(Write::Add(AddComment {
                repository: repository.clone(),
                branch: branch.clone(),
                head: head.clone(),
                path: path.to_string(),
                place: place.clone(),
                says,
            })))
        };
        let delete = |it: &ThreadNow| {
            Some(Step::Ask(Write::Delete(DeleteComment {
                repository: repository.clone(),
                branch: branch.clone(),
                comment: it.thread.comment.number,
            })))
        };
        match (&self.does, standing) {
            (_, Standing::OnItsWay) => Some(Step::IsOnItsWay(self.clone())),
            (Does::Stamp(kind), Standing::NotSent(it)) if stamp_of(it) == Some(*kind) => None,
            (Does::Stamp(kind), _) => add(Says {
                stamp: Some(*kind),
                words: None,
            }),
            (Does::Say(words), _) => add(Says {
                stamp: None,
                words: Some(Words {
                    text: words.clone(),
                    given: Given::Typed,
                }),
            }),
            (Does::SayNothing, Standing::NotSent(it)) => {
                match (stamp_of(it), &it.thread.comment.words) {
                    (_, None) => None,
                    (None, Some(_)) => delete(it),
                    (Some(stamp), Some(_)) => Some(Step::Ask(Write::Change(ChangeComment {
                        repository: repository.clone(),
                        branch: branch.clone(),
                        comment: it.thread.comment.number,
                        says: Says {
                            stamp: Some(stamp),
                            words: None,
                        },
                    }))),
                }
            }
            (Does::TakeOff, Standing::NotSent(it)) => delete(it),
            (Does::TakeOff, Standing::Sent(it)) => Some(Step::Ask(Write::Resolve(ResolveThread {
                repository: repository.clone(),
                branch: branch.clone(),
                named: NamedThread::Thread(it.thread.id),
            }))),
            (Does::TakeOff, Standing::Nothing) => {
                stamps::is_partly_on(threads, path, place).then_some(Step::IsElsewhere)
            }
            (Does::SayNothing, _) => None,
        }
    }
}

/// The stamp of `it`. The one on lines that the change took out is set by the same key as Delete.
fn stamp_of(it: &ThreadNow) -> Option<StampKind> {
    let kind = it.thread.comment.stamp.as_ref()?.kind;
    Some(match kind {
        StampKind::PutBack => StampKind::Delete,
        kind => kind,
    })
}

/// Puts what review did at `at` into `threads`.
fn lay_in(threads: &mut Threads, at: &Spot, wrote: Wrote) {
    let Threads::Ready { threads } = threads else {
        return;
    };
    match wrote {
        Wrote::Changed(changed) => {
            let Changed { thread, before } = *changed;
            if let Some(before) = before {
                threads.retain(|it| it.thread.id != before.id || it.thread.id == thread.id);
            }
            match threads.iter_mut().find(|it| it.thread.id == thread.id) {
                Some(it) => it.thread = thread,
                None => threads.push(ThreadNow {
                    thread,
                    sits: Sits::At {
                        path: at.path.to_string(),
                        place: at.place.clone(),
                    },
                }),
            }
        }
        Wrote::Deleted(gone) => threads.retain(|it| it.thread.id != gone.id),
        Wrote::Resolved(resolved) => {
            if let Some(it) = threads.iter_mut().find(|it| it.thread.id == resolved.id) {
                it.thread = *resolved;
            }
        }
    }
}
