//! What I do with the stamps, on its way to review one after the other.
//!
//! A key may follow another before review answered the first: `R` and then `C`. What the second does depends on what the
//! first left there, so each waits for the answer to the one before it, and is worked out then. Sending waits in the same
//! queue, so it takes the stamp along that I set just before.

use std::collections::{BTreeSet, VecDeque};

use komrade_hq_shell::{ChangeRef, FilePath, Goes, RowId, StepId, StepOutcome};
use komrade_kernel::{Address, MessageId};
use komrade_review_api::{
    AddComment, ChangeComment, Changed, DeleteComment, DraftError, EndSending, FinishedReview,
    Given, NamedThread, OnThePlace, Place, ReopenThread, ResolveThread, RestoreComment, Says,
    Sending, Sits, StampKind, Stands, Thread, ThreadNow, Threads, Words, WrittenText,
};

use crate::finishing::Finish;
use crate::sending::{CannotSend, Comes, Sends};
use crate::stamps::{self, Standing};
use crate::undoing::{
    ForHistory, Operation, Refusals, StepNews, came_of_writing, said, step_of, there,
};

/// What somebody is asked to do with what I write on the code: review, or the mail that takes it to an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write {
    Add(AddComment),
    Change(ChangeComment),
    Delete(DeleteComment),
    /// Put back one that went.
    Restore(RestoreComment),
    Resolve(ResolveThread),
    Reopen(ReopenThread),
    Take(Take),
    Mail(Mailing),
    End(EndSending),
    /// Finish the review of what I wrote before this.
    Finish(Box<Finish>),
}

/// Take what was not sent of `change`, to send it to `to`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Take {
    pub change: ChangeRef,
    /// What tells the request from every other one of this window. No other window may have the same request.
    pub request: u64,
    /// None when nobody is there to send more to. Then only what is on its way already goes again.
    pub to: Option<Address>,
}

/// Mail what was taken of `change`, as it was taken. Asked twice, it is sent once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailing {
    pub change: ChangeRef,
    pub sending: Sending,
}

/// What was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrote {
    /// The thread, and the one of its place as it was before.
    Changed(Box<Changed>),
    /// The comment went.
    Deleted(Box<Thread>),
    Resolved(Box<Thread>),
    /// This is on its way.
    Taken {
        sending: Box<Sending>,
        since: Since,
    },
    /// What came of the mail.
    Mailed(Mailed),
    /// The sending ended, and its threads stand so now.
    Ended(Vec<Thread>),
    /// The review is kept.
    Finished(Box<FinishedReview>),
}

/// Since when something is on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    /// It was taken just now.
    Now,
    /// It was taken before, and nobody said how that ended. What I wrote since then is not in it.
    Before,
}

/// What came of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mailed {
    Sent {
        message: MessageId,
        /// Why nobody reads it now, when nobody does. It waits in its mailbox all the same.
        nobody_reads: Option<String>,
    },
    /// It was sent before, and cannot be read any more.
    Damaged,
    Refused {
        reason: String,
    },
    /// It may have been sent. The same request finds out.
    NotKnown {
        reason: String,
    },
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
    /// Say `words` next to the stamp, or alone, where I saw the words `were`.
    Say {
        words: WrittenText,
        were: WrittenText,
    },
    /// Say no words any more, where I saw the words `were`.
    SayNothing {
        were: WrittenText,
    },
    TakeOff,
    /// Ask again for what is resolved.
    AskAgain,
}

/// Something I did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Intent {
    /// Something at a place of the code.
    At { at: Spot, does: Does },
    /// Something with a thread, wherever it is: one of the list may have lost its place.
    With {
        change: ChangeRef,
        thread: u32,
        does: Does,
    },
    /// Send what was not sent.
    Send(Box<Sends>),
    /// Finish a review. Once it is kept, `along` goes.
    Finish {
        finish: Box<Finish>,
        along: Box<Sends>,
    },
    /// Take something back, or do it again.
    ForHistory {
        history: ForHistory,
        change: ChangeRef,
        asks: Box<Operation>,
        /// The other operation of its step.
        other: Box<Operation>,
    },
    /// Take back what this step is, once review answered it.
    TakeBack { change: ChangeRef, step: StepId },
}

/// What the state does after a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Ask(Box<Write>),
    /// What stands there is on its way, so nothing was done.
    IsOnItsWay {
        path: FilePath,
        does: Does,
    },
    /// Nothing was done, and review was not asked: it would say this.
    Refused {
        does: Does,
        error: DraftError,
    },
    /// Nothing is on exactly this place to take off, and something is on a part of it, or on more.
    IsElsewhere,
    /// Nothing was taken back or set again, as it is on its way.
    StaysOnItsWay {
        history: ForHistory,
        asks: Box<Operation>,
        /// The other operation of its step.
        other: Box<Operation>,
    },
    /// Nothing went.
    CannotSend {
        change: ChangeRef,
        why: CannotSend,
    },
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
    /// What the stream says of other code than is on the screen.
    of_newer_code: Option<OfNewerCode>,
}

/// What I wrote on a change, as it is on code that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
struct OfNewerCode {
    threads: Threads,
    /// The same with every answer that came after it. It is never shown, as the stream may have said something later.
    with_answers: Threads,
}

impl Heard {
    /// The stream says `threads`.
    pub(crate) fn hear(&mut self, threads: Threads) {
        self.threads = threads;
        self.times += 1;
        self.with_answers = None;
        self.of_newer_code = None;
    }

    /// The stream says `threads`, which are on code that is not on the screen yet.
    pub(crate) fn hear_of_newer_code(&mut self, threads: Threads) {
        self.of_newer_code = Some(OfNewerCode {
            with_answers: threads.clone(),
            threads,
        });
    }

    /// The code that waited is on the screen.
    pub(crate) fn newer_code_shows(&mut self) {
        if let Some(OfNewerCode {
            threads,
            with_answers,
        }) = self.of_newer_code.take()
        {
            self.hear(threads);
            self.with_answers = Some(with_answers);
        }
    }

    /// What the window shows.
    pub(crate) fn shown(&self) -> &Threads {
        &self.threads
    }

    /// What I do next is worked out from this.
    pub(crate) fn latest(&self) -> &Threads {
        self.with_answers.as_ref().unwrap_or(&self.threads)
    }

    /// What review has, also on code that waits. A sending takes all of it.
    pub(crate) fn to_send(&self) -> &Threads {
        match &self.of_newer_code {
            Some(newer) => &newer.with_answers,
            None => self.latest(),
        }
    }

    /// Review did `wrote` at what `asked` names.
    pub(crate) fn answered(&mut self, asked: &Asked, wrote: &Wrote) {
        let intent = &asked.intent;
        if let Some(newer) = &mut self.of_newer_code {
            lay_in(&mut newer.with_answers, intent, wrote);
        }
        if self.times != asked.heard {
            let latest = self
                .with_answers
                .get_or_insert_with(|| self.threads.clone());
            lay_in(latest, intent, wrote);
            return;
        }
        if let Some(latest) = &mut self.with_answers {
            lay_in(latest, intent, wrote);
        }
        lay_in(&mut self.threads, intent, wrote);
    }
}

/// What was asked for and is not answered yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) intent: Intent,
    /// The step that it is, when it is something that I did.
    step: Option<StepId>,
    /// How often the stream had said what is on the change by then.
    heard: u64,
}

/// What I did that review has not answered yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Drafting {
    asked: Option<Asked>,
    waiting: VecDeque<Waits>,
    /// What is not asked any more, and was not said yet.
    given_up: Vec<Step>,
    /// How many requests this window made.
    requests: u64,
    /// How many things I did on the code.
    gestures: u64,
    news: Vec<StepNews>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Waits {
    intent: Intent,
    step: Option<StepId>,
}

impl Drafting {
    pub(crate) fn push(&mut self, intent: Intent) {
        let step = match &intent {
            Intent::At { .. } | Intent::With { .. } => {
                self.gestures += 1;
                let step = StepId::new("stamps", self.gestures);
                self.news.push(StepNews::Began(step));
                Some(step)
            }
            Intent::Send(_)
            | Intent::Finish { .. }
            | Intent::ForHistory { .. }
            | Intent::TakeBack { .. } => None,
        };
        self.waiting.push_back(Waits { intent, step });
    }

    /// Takes back what `step` does, once review answered that. What I do after this comes after it. Nothing, when `step` is
    /// none of what waits for an answer.
    pub(crate) fn push_back_of(&mut self, step: StepId) {
        let asked = self.asked.iter().map(|it| (it.step, &it.intent));
        let waiting = self.waiting.iter().map(|it| (it.step, &it.intent));
        let of = asked.chain(waiting).find(|(it, _)| *it == Some(step));
        if let Some(change) = of.map(|(_, intent)| intent.change().clone()) {
            self.push(Intent::TakeBack { change, step });
        }
    }

    /// What `step` was is known now, or that it changed nothing. An undo that waits for it knows what to ask then.
    fn became(&mut self, step: StepId, what: Option<komrade_hq_shell::Step<Operation>>) {
        let is_it =
            |it: &Waits| matches!(&it.intent, Intent::TakeBack { step: of, .. } if *of == step);
        if let Some(at) = self.waiting.iter().position(is_it) {
            match &what {
                Some(what) => {
                    let change = self.waiting[at].intent.change().clone();
                    let goes = Goes::Back;
                    self.waiting[at].intent = Intent::ForHistory {
                        history: ForHistory { step, goes },
                        change,
                        asks: Box::new(what.puts_back.clone()),
                        other: Box::new(what.sets.clone()),
                    };
                }
                None => {
                    self.waiting.remove(at);
                }
            }
        }
        let what = what.map(Box::new);
        self.news.push(StepNews::Became { step, what });
    }

    /// What became of the steps since this was asked last.
    pub(crate) fn news(&mut self) -> Vec<StepNews> {
        std::mem::take(&mut self.news)
    }

    /// Does `intent` before what waits: it is the rest of what was asked for last.
    pub(crate) fn resume(&mut self, intent: Intent) {
        self.waiting.push_front(Waits { intent, step: None });
    }

    /// What is next of what waits, while `is_loading` says whether what I wrote on a change is still to come.
    ///
    /// What I do on the code names what I saw there, so it waits for that. What I did after it on that change waits behind
    /// it, and so does a sending with that change among its own, as a whole.
    fn next(&mut self, is_loading: impl Fn(&ChangeRef) -> bool) -> Option<Waits> {
        let mut held = BTreeSet::new();
        let may_go = |Waits { intent, .. }: &Waits| {
            let waits = matches!(intent, Intent::At { at, .. } if is_loading(&at.change))
                || intent.changes().any(|it| held.contains(it));
            if waits {
                held.extend(intent.changes().cloned());
            }
            !waits
        };
        let at = self.waiting.iter().position(may_go)?;
        self.waiting.remove(at)
    }

    /// Goes on with what waits, as far as review is asked nothing. `heard` is what the stream
    /// of a change said, with the head that its files are of, and `says_more` whether it still says what is new.
    pub(crate) fn go_on<'a>(
        &mut self,
        heard: impl Fn(&ChangeRef) -> Option<(&'a Heard, Option<&'a str>)>,
        says_more: impl Fn(&ChangeRef) -> bool,
    ) -> Vec<Step> {
        let latest = |change: &ChangeRef| match heard(change) {
            Some((heard, _)) => heard.latest(),
            None => &Threads::Loading,
        };
        let is_loading =
            |change: &ChangeRef| says_more(change) && *latest(change) == Threads::Loading;
        let mut steps = std::mem::take(&mut self.given_up);
        while self.asked.is_none()
            && let Some(Waits { intent, step: mine }) = self.next(is_loading)
        {
            let latest = latest(intent.change());
            let (heard, now) = heard(intent.change()).unzip();
            if let Some(now) = now.flatten()
                && let Some(refused) = intent.is_of_another_head(now)
            {
                steps.push(refused);
                if let Some(mine) = mine {
                    self.became(mine, None);
                }
                continue;
            }
            let (intent, step) = match intent {
                Intent::Send(sends) => {
                    let change = sends.change().clone();
                    let cannot = |why| Step::CannotSend { change, why };
                    let to_send = heard.map_or(&Threads::Loading, Heard::to_send);
                    match (*sends).comes(to_send, &mut self.requests) {
                        Comes::Asks(sends, write) => {
                            (Intent::Send(Box::new(sends)), Some(Step::Ask(write)))
                        }
                        Comes::GoesOn(sends, why) => {
                            steps.extend(why.map(cannot));
                            self.resume(Intent::Send(Box::new(sends)));
                            continue;
                        }
                        Comes::Ends(why) => {
                            steps.extend(why.map(cannot));
                            continue;
                        }
                    }
                }
                other => {
                    let step = other.comes(latest);
                    (other, step)
                }
            };
            if let Some(Step::Ask(_)) = &step {
                let heard = heard.map_or(0, |it| it.times);
                self.asked = Some(Asked {
                    intent,
                    step: mine,
                    heard,
                });
            } else if let Some(mine) = mine {
                self.became(mine, None);
            }
            steps.extend(step);
        }
        steps
    }

    /// Review answered: what it was asked for.
    pub(crate) fn answered(
        &mut self,
        answer: &Result<Wrote, NotWritten>,
        refusals: &Refusals,
        gone: &BTreeSet<ChangeRef>,
    ) -> Option<Asked> {
        let asked = self.asked.take()?;
        let change = asked.intent.change();
        if let Some(step) = asked.step {
            let what = answer.as_ref().ok();
            self.became(step, what.and_then(|wrote| step_of(change, wrote)));
        }
        match (&asked.intent, answer) {
            (Intent::ForHistory { history, .. }, answer) => self.news.push(StepNews::Came {
                step: history.step,
                outcome: Box::new(came_of_writing(change, *history, answer, refusals, gone)),
            }),
            (Intent::Send(_), Ok(Wrote::Taken { sending, .. })) => {
                self.news.push(StepNews::Sent {
                    change: change.clone(),
                    comments: sending.comments.clone(),
                });
                self.gives_up_what_goes(change, &sending.comments);
            }
            (
                Intent::Send(_)
                | Intent::Finish { .. }
                | Intent::At { .. }
                | Intent::With { .. }
                | Intent::TakeBack { .. },
                _,
            ) => {}
        }
        Some(asked)
    }

    /// These `comments` of `change` are on their way, and what waits to take one of them back or to set it again is not
    /// asked any more. The mail may refuse them, and the steps are gone by then: nothing could bring back what it took.
    fn gives_up_what_goes(&mut self, change: &ChangeRef, comments: &[u32]) {
        for waits in std::mem::take(&mut self.waiting) {
            match waits.intent {
                Intent::ForHistory {
                    history,
                    change: of,
                    asks,
                    other,
                } if of == *change
                    && [&asks, &other]
                        .iter()
                        .filter_map(|it| it.comment())
                        .any(|number| comments.contains(&number)) =>
                {
                    self.news.push(StepNews::Came {
                        step: history.step,
                        outcome: Box::new(StepOutcome::Refused),
                    });
                    self.given_up.push(Step::StaysOnItsWay {
                        history,
                        asks,
                        other,
                    });
                }
                _ => self.waiting.push_back(waits),
            }
        }
    }

    /// Whether something that I did on `change` before I finished its review waits for an answer still.
    pub(crate) fn waits_before_the_review(&self, change: &ChangeRef) -> bool {
        let asked = self.asked.iter().map(|it| &it.intent);
        let all = asked.chain(self.waiting.iter().map(|it| &it.intent));
        let mut before = all.take_while(|it| match it {
            Intent::Finish { finish, .. } => finish.change != *change,
            Intent::At { .. }
            | Intent::With { .. }
            | Intent::Send(_)
            | Intent::ForHistory { .. }
            | Intent::TakeBack { .. } => true,
        });
        before.any(|it| it.changes().any(|it| it == change))
    }

    /// Whether the last thing I did is sending what is on the changes of `row`, and that goes on still.
    pub(crate) fn sends_last(&self, row: &RowId) -> bool {
        let asked = self.asked.as_ref().map(|it| &it.intent);
        match self.waiting.back().map(|it| &it.intent).or(asked) {
            Some(Intent::Send(sends)) => sends.row() == row,
            Some(
                Intent::At { .. }
                | Intent::With { .. }
                | Intent::Finish { .. }
                | Intent::ForHistory { .. }
                | Intent::TakeBack { .. },
            )
            | None => false,
        }
    }

    /// What my words on `at` will be once all this is done, when something of it is about those. `comment` is the number of
    /// what stands there.
    pub(crate) fn words_at(&self, at: &Spot, comment: Option<u32>) -> Option<Option<&WrittenText>> {
        self.words_after(&at.change, comment, |intent| match intent {
            Intent::At { at: other, does } if other == at => Some(does),
            Intent::At { .. }
            | Intent::With { .. }
            | Intent::Send(_)
            | Intent::Finish { .. }
            | Intent::ForHistory { .. }
            | Intent::TakeBack { .. } => None,
        })
    }

    /// The same for the words of `it`, a thread of `change`.
    pub(crate) fn words_of(&self, change: &ChangeRef, it: &Thread) -> Option<Option<&WrittenText>> {
        self.words_after(change, Some(it.comment.number), |intent| match intent {
            Intent::With {
                change: of,
                thread,
                does,
            } if (of, *thread) == (change, it.id) => Some(does),
            Intent::At { .. }
            | Intent::With { .. }
            | Intent::Send(_)
            | Intent::Finish { .. }
            | Intent::ForHistory { .. }
            | Intent::TakeBack { .. } => None,
        })
    }

    fn words_after<'a>(
        &'a self,
        change: &ChangeRef,
        comment: Option<u32>,
        does_there: impl Fn(&'a Intent) -> Option<&'a Does>,
    ) -> Option<Option<&'a WrittenText>> {
        let asked = self.asked.iter().map(|it| (it.step, &it.intent));
        let waiting = self.waiting.iter().map(|it| (it.step, &it.intent));
        let mut there = MyWords {
            comment,
            words: None,
        };
        let mut before_steps = Vec::new();
        for (step, intent) in asked.chain(waiting) {
            if let Some(does) = does_there(intent) {
                let words = does.found_words().or(there.words);
                before_steps.extend(step.map(|step| (step, MyWords { words, ..there })));
                there.words = does.leaves_words().or(there.words);
                continue;
            }
            match intent {
                Intent::ForHistory {
                    change: of, asks, ..
                } if of == change => there = there.after(asks),
                Intent::TakeBack { step, .. } => {
                    let was = before_steps.iter().find(|(it, _)| it == step);
                    there = was.map_or(there, |(_, was)| *was);
                }
                Intent::At { .. }
                | Intent::With { .. }
                | Intent::Send(_)
                | Intent::Finish { .. }
                | Intent::ForHistory { .. } => {}
            }
        }
        there.words
    }
}

/// What will stand on a place, as far as what waits says it.
#[derive(Debug, Clone, Copy)]
struct MyWords<'a> {
    comment: Option<u32>,
    /// None while nothing that waits is about them.
    words: Option<Option<&'a WrittenText>>,
}

impl<'a> MyWords<'a> {
    fn after(self, operation: &'a Operation) -> Self {
        let text = |words: &'a Option<Words>| Some(words.as_ref().map(|it| &it.text));
        match operation {
            Operation::Change(it) if Some(it.comment) == self.comment => Self {
                words: text(&it.says.words),
                ..self
            },
            Operation::Delete(it) if Some(it.comment) == self.comment => Self {
                comment: None,
                words: Some(None),
            },
            Operation::Restore(it) => match &it.saw {
                OnThePlace::Comment { comment, .. } if Some(*comment) == self.comment => Self {
                    comment: Some(it.thread.comment.number),
                    words: text(&it.thread.comment.words),
                },
                // Review says where one is that comes back on a place of its own.
                OnThePlace::Comment { .. } | OnThePlace::Nothing => self,
            },
            Operation::Mark(_) | Operation::Change(_) | Operation::Delete(_) => self,
        }
    }
}

impl Does {
    /// The words that are there after it, when it is about those.
    fn leaves_words(&self) -> Option<Option<&WrittenText>> {
        match self {
            Self::Say { words, .. } => Some(Some(words)),
            Self::SayNothing { .. } | Self::TakeOff => Some(None),
            Self::Stamp(_) | Self::AskAgain => None,
        }
    }

    /// The words that I saw there before it, when it is about those.
    fn found_words(&self) -> Option<Option<&WrittenText>> {
        match self {
            Self::Say { were, .. } | Self::SayNothing { were } => Some(Some(were)),
            Self::Stamp(_) | Self::TakeOff | Self::AskAgain => None,
        }
    }
}

impl Intent {
    /// Every change that it is about: a sending goes to more than one.
    fn changes(&self) -> impl Iterator<Item = &ChangeRef> {
        let (one, sends) = match self {
            Self::Send(sends) => (None, Some(sends.changes())),
            Self::At { .. }
            | Self::With { .. }
            | Self::Finish { .. }
            | Self::ForHistory { .. }
            | Self::TakeBack { .. } => (Some(self.change()), None),
        };
        one.into_iter().chain(sends.into_iter().flatten())
    }

    pub(crate) fn change(&self) -> &ChangeRef {
        match self {
            Self::At { at, .. } => &at.change,
            Self::With { change, .. }
            | Self::ForHistory { change, .. }
            | Self::TakeBack { change, .. } => change,
            Self::Send(sends) => sends.change(),
            Self::Finish { finish, .. } => &finish.change,
        }
    }

    /// Whether it waited until the change had another head. Review looks at the head of what I add alone, so what is to go
    /// from a place could be another stamp by now.
    fn is_of_another_head(&self, now: &str) -> Option<Step> {
        let Self::At { at, does } = self else {
            return None;
        };
        let goes = match does {
            Does::SayNothing { .. } | Does::TakeOff => true,
            Does::Stamp(_) | Does::Say { .. } | Does::AskAgain => false,
        };
        (goes && at.head != now).then(|| Step::Refused {
            does: does.clone(),
            error: DraftError::AnotherHead {
                head: at.head.clone(),
                now: now.to_owned(),
            },
        })
    }

    /// What comes of it now that its turn is there. Nothing, when what it would do is so already.
    fn comes(&self, threads: &Threads) -> Option<Step> {
        match self {
            Self::At { at, does } => comes_at(at, does, threads),
            Self::With {
                change,
                thread,
                does,
            } => {
                let it = match threads {
                    Threads::Ready { threads } => threads.iter().find(|it| it.thread.id == *thread),
                    Threads::Loading | Threads::NotRead => None,
                };
                match (it, does) {
                    (Some(it), _) => comes_with(change, it, does, threads),
                    // My words are nowhere else.
                    (None, Does::Say { .. }) => Some(Step::Refused {
                        does: does.clone(),
                        error: DraftError::NoSuchThread { thread: *thread },
                    }),
                    (
                        None,
                        Does::Stamp(_) | Does::SayNothing { .. } | Does::TakeOff | Does::AskAgain,
                    ) => None,
                }
            }
            Self::Finish { finish, .. } => ask(Write::Finish(finish.clone())),
            Self::ForHistory { asks, .. } => asks.clone().writes().and_then(ask),
            Self::Send(_) | Self::TakeBack { .. } => None,
        }
    }
}

fn comes_at(at: &Spot, does: &Does, threads: &Threads) -> Option<Step> {
    let Spot {
        change,
        head,
        path,
        place,
    } = at;
    let standing = Standing::at(threads, path, place);
    // Review keeps what a comment on the same place says besides.
    let add = |says: Says| {
        ask(Write::Add(AddComment {
            repository: change.repository.clone(),
            branch: change.branch.clone(),
            head: head.clone(),
            path: path.to_string(),
            place: place.clone(),
            says,
            saw: match standing {
                Standing::NotSent(it) => as_i_saw_it(it, does).map_or(
                    // Words alone, which I did not see: to me nothing was there.
                    OnThePlace::Nothing,
                    |says| OnThePlace::Comment {
                        comment: it.thread.comment.number,
                        says,
                    },
                ),
                Standing::Nothing | Standing::OnItsWay | Standing::Sent(_) => OnThePlace::Nothing,
            },
        }))
    };
    match (does, standing) {
        (_, Standing::OnItsWay) => Some(Step::IsOnItsWay {
            path: path.clone(),
            does: does.clone(),
        }),
        (Does::Stamp(kind), Standing::NotSent(it)) if stamp_of(it) == Some(*kind) => None,
        (Does::Stamp(kind), _) => add(Says {
            stamp: Some(*kind),
            words: None,
            suggestion: None,
        }),
        (Does::Say { words, .. }, _) => add(Says {
            stamp: None,
            words: Some(typed(words)),
            suggestion: None,
        }),
        (Does::SayNothing { .. } | Does::TakeOff, Standing::NotSent(it))
        | (Does::TakeOff, Standing::Sent(it)) => comes_with(change, it, does, threads),
        (Does::TakeOff, Standing::Nothing) => {
            stamps::is_partly_on(threads, path, place).then_some(Step::IsElsewhere)
        }
        (Does::SayNothing { .. } | Does::AskAgain, _) => None,
    }
}

/// What comes of doing `does` with the thread `it` of `change`, which is one of `threads`.
fn comes_with(change: &ChangeRef, it: &ThreadNow, does: &Does, threads: &Threads) -> Option<Step> {
    let (repository, branch) = (change.repository.clone(), change.branch.clone());
    let (id, comment) = (it.thread.id, &it.thread.comment);
    let number = comment.number;
    let is_sent = || {
        Some(Step::Refused {
            does: does.clone(),
            error: DraftError::WasSent { comment: number },
        })
    };
    let saw = match (as_i_saw_it(it, does), &it.thread.stands) {
        (Some(saw), _) => saw,
        (None, Stands::NotSent) => {
            return Some(Step::Refused {
                does: does.clone(),
                error: DraftError::SaysAnother { comment: number },
            });
        }
        // It is refused for how it stands.
        (None, Stands::OnItsWay | Stands::Sent { .. } | Stands::Resolved { .. }) => Says::default(),
    };
    let says = |stamp, words, suggestion| {
        ask(Write::Change(ChangeComment {
            repository: repository.clone(),
            branch: branch.clone(),
            comment: number,
            says: Says {
                stamp,
                words,
                suggestion,
            },
            saw: saw.clone(),
        }))
    };
    let kind = comment.stamp.as_ref().map(|stamp| stamp.kind);
    let suggestion = || comment.suggestion.clone();
    match (does, &it.thread.stands) {
        (Does::TakeOff, Stands::Resolved { .. }) => None,
        (Does::AskAgain, Stands::Resolved { .. }) => ask(Write::Reopen(ReopenThread {
            repository,
            branch,
            thread: id,
            saw: match &it.sits {
                Sits::At { path, place } => {
                    not_sent_on(Standing::at(threads, &FilePath::new(path.clone()), place))
                }
                // On no place I saw nothing, so review replaces nothing there.
                Sits::Outdated { .. } | Sits::Gone { .. } | Sits::NotKnown => OnThePlace::Nothing,
            },
        })),
        (Does::AskAgain, Stands::NotSent | Stands::OnItsWay | Stands::Sent { .. }) => None,
        (_, Stands::OnItsWay) => Some(Step::IsOnItsWay {
            path: path_of(it),
            does: does.clone(),
        }),
        (Does::TakeOff, Stands::Sent { .. }) => ask(Write::Resolve(ResolveThread {
            repository,
            branch,
            named: NamedThread::Thread(id),
        })),
        (Does::Stamp(_) | Does::Say { .. }, Stands::Sent { .. } | Stands::Resolved { .. }) => {
            is_sent()
        }
        (Does::SayNothing { .. }, Stands::Sent { .. } | Stands::Resolved { .. }) => is_sent(),
        (Does::Stamp(wanted), Stands::NotSent) if stamp_of(it) == Some(*wanted) => None,
        (Does::Stamp(wanted), Stands::NotSent) => {
            // A stamp takes the place of a suggestion.
            says(Some(*wanted), comment.words.clone(), None)
        }
        (Does::Say { words, .. }, Stands::NotSent) => says(kind, Some(typed(words)), suggestion()),
        (Does::SayNothing { .. }, Stands::NotSent) if comment.words.is_none() => None,
        (Does::SayNothing { .. }, Stands::NotSent)
            if kind.is_some() || comment.suggestion.is_some() =>
        {
            says(kind, None, suggestion())
        }
        (Does::TakeOff | Does::SayNothing { .. }, Stands::NotSent) => {
            ask(Write::Delete(DeleteComment {
                repository,
                branch,
                comment: number,
                saw,
            }))
        }
    }
}

/// What stands there that was not sent, as this window knows it.
fn not_sent_on(standing: Standing<'_>) -> OnThePlace {
    match standing {
        Standing::NotSent(it) => there(&it.thread),
        Standing::Nothing | Standing::OnItsWay | Standing::Sent(_) => OnThePlace::Nothing,
    }
}

/// What `it` says, with the words that I saw there: those of a field are the ones from when I opened it. None when that
/// is nothing.
fn as_i_saw_it(it: &ThreadNow, does: &Does) -> Option<Says> {
    let mut says = said(&it.thread);
    let were = match does {
        Does::Say { were, .. } | Does::SayNothing { were } => were.as_str().trim(),
        Does::Stamp(_) | Does::TakeOff | Does::AskAgain => return Some(says),
    };
    let given = says.words.map_or(Given::Typed, |words| words.given);
    says.words = (!were.is_empty()).then(|| Words {
        text: WrittenText::new(were),
        given,
    });
    (says != Says::default()).then_some(says)
}

fn ask(write: Write) -> Option<Step> {
    Some(Step::Ask(Box::new(write)))
}

fn typed(words: &WrittenText) -> Words {
    Words {
        text: words.clone(),
        given: Given::Typed,
    }
}

/// The path of the file that `it` is in now, or was in last.
pub(crate) fn path_of(it: &ThreadNow) -> FilePath {
    let path = match &it.sits {
        Sits::At { path, .. } | Sits::Outdated { path } | Sits::Gone { path } => path,
        Sits::NotKnown => &it.thread.written.path,
    };
    FilePath::new(path.clone())
}

/// The stamp of `it`. The one on lines that the change took out is set by the same key as Delete.
fn stamp_of(it: &ThreadNow) -> Option<StampKind> {
    let kind = it.thread.comment.stamp.as_ref()?.kind;
    Some(match kind {
        StampKind::PutBack => StampKind::Delete,
        kind => kind,
    })
}

/// Puts what was done for `intent` into `threads`.
fn lay_in(threads: &mut Threads, intent: &Intent, wrote: &Wrote) {
    let Threads::Ready { threads } = threads else {
        return;
    };
    let mut stands_as = |now: &Thread| {
        if let Some(it) = threads.iter_mut().find(|it| it.thread.id == now.id) {
            it.thread = now.clone();
        }
    };
    match wrote {
        Wrote::Changed(changed) => {
            let Changed { thread, before } = &**changed;
            // One that asks again is where the one was that it is about.
            let sits = match intent {
                Intent::At { at, .. } => Some(Sits::At {
                    path: at.path.to_string(),
                    place: at.place.clone(),
                }),
                Intent::With { thread: about, .. } => {
                    let it = threads.iter().find(|it| it.thread.id == *about);
                    it.map(|it| it.sits.clone())
                }
                // The stream says where one is that came back on a place of its own.
                Intent::ForHistory { .. } => {
                    let of = before.as_ref().map(|it| it.id);
                    let it = threads.iter().find(|it| Some(it.thread.id) == of);
                    it.map(|it| it.sits.clone())
                }
                Intent::Send(_) | Intent::Finish { .. } | Intent::TakeBack { .. } => None,
            };
            if let Some(before) = before {
                threads.retain(|it| it.thread.id != before.id || it.thread.id == thread.id);
            }
            match threads.iter_mut().find(|it| it.thread.id == thread.id) {
                Some(it) => it.thread = thread.clone(),
                None => threads.extend(sits.map(|sits| ThreadNow {
                    thread: thread.clone(),
                    sits,
                })),
            }
        }
        Wrote::Deleted(gone) => threads.retain(|it| it.thread.id != gone.id),
        Wrote::Resolved(resolved) => stands_as(resolved),
        Wrote::Ended(ended) => ended.iter().for_each(stands_as),
        Wrote::Taken { sending, .. } => {
            let goes = |it: &&mut ThreadNow| {
                it.thread.stands == Stands::NotSent
                    && sending.comments.contains(&it.thread.comment.number)
            };
            for it in threads.iter_mut().filter(goes) {
                it.thread.stands = Stands::OnItsWay;
            }
        }
        Wrote::Mailed(_) | Wrote::Finished(_) => {}
    }
}
