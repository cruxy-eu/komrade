//! What I write on the code of the changes of a window: the stamps and the words that review said, what I do with them that
//! it has not answered yet, and the field for my words.
//!
//! [`ChangeState`](crate::ChangeState) holds it, and says where I am: what a stamp would be on now, and which head the code
//! is of.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use komrade_hq_shell::{
    ChangeRef, Copied, CopyButton, FilePath, Goes, RowId, StepId, Toast, ToastButton, ToastSubject,
    ToastTone,
};
use komrade_kernel::SessionId;
use komrade_review_api::{DraftError, Place, Stands, ThreadNow, Threads, WrittenText};

use crate::drafting::{Does, Drafting, Heard, Intent, NotWritten, Spot, Step, Wrote, path_of};
use crate::list::{
    self, Agents, ListAt, ListRow, ListWords, Listed, OnChange, Picked, StampList, StampedFile,
    StampsView, Toward,
};
use crate::ring::{Comes, Opens, Ring, RingInput};
use crate::selection::Selection;
use crate::sending::{Behind, CannotSend, Sends};
use crate::stamps::{self, NoPlace, StampView, Standing};
use crate::state::{ChangeCommand, ChangeEvent};
use crate::undoing::{ForHistory, InTheWay, Operation, Refusals, StepNews};
use crate::view::{Acted, Code, FilesView, WordsField};
use crate::words::{self, Named};

/// What I write on the code of the changes of a window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Stamping {
    /// What I wrote on each change, as far as its stream said it.
    heard: BTreeMap<ChangeRef, Heard>,
    /// What I did that review has not answered yet.
    drafting: Drafting,
    /// The words that I write.
    writing: Option<Writing>,
    keys: KeysAre,
    /// How many fields for my words there were: the key of the last one.
    fields: u64,
    /// How often review did not take my words.
    words_lost: u64,
    /// What I did last somewhere in the code.
    acted: Option<Acted>,
    /// The stamp that I clicked, while what I selected is what it is on.
    chosen: Option<Chosen>,
    /// Where I am in the list of them, while that is open.
    listed: Option<Listed>,
    /// Who they can be sent to.
    agents: Option<Agents>,
    /// The session that I picked to send those of a row to.
    to: BTreeMap<RowId, SessionId>,
    /// The comments whose file could not be read when their change was to be sent.
    hold_up: BTreeMap<ChangeRef, HoldsUp>,
    /// The changes of which I was told that something may be on its way.
    not_sure: BTreeMap<ChangeRef, LastSeen>,
    /// The one of them that I want to see in the list, until its row is in front.
    shows: Option<ChangeRef>,
    ring: Option<RingAt>,
}

/// Whether anything of a change was on its way when its stream last said how that stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LastSeen {
    NotOnItsWay,
    OnItsWay,
}

/// A comment whose file could not be read, so nothing of its change was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HoldsUp {
    /// The row that I sent it from.
    row: RowId,
    /// Its number.
    comment: u32,
}

/// The ring of the stamps, and what it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RingAt {
    ring: Ring,
    about: RingAbout,
}

/// What the ring is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RingAbout {
    /// What I selected, or the marked line.
    Code(Selection),
    /// A row of the list.
    Thread { change: ChangeRef, thread: u32 },
}

/// What I selected, or the marked line, as a stamp would be on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct There {
    pub(crate) at: Spot,
    /// The rows of the code that it is on.
    pub(crate) rows: Range<usize>,
    pub(crate) selection: Selection,
}

/// My own words on a place of the code, while I write them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Writing {
    key: u64,
    about: About,
    /// The ones that were there.
    were: WrittenText,
    words: WrittenText,
}

/// What I write words about.
#[derive(Debug, Clone, PartialEq, Eq)]
enum About {
    Code {
        at: Spot,
        rows: Range<usize>,
        /// What I selected there. The words end with it.
        selection: Selection,
    },
    /// A row of the list. The words end with the list.
    Thread { change: ChangeRef, thread: u32 },
}

/// A stamp that I clicked. What it is on can be less than the selection says: in one column, new lines with old ones
/// between them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Chosen {
    /// The same rows are other lines in another file, and at another head.
    at: Spot,
}

/// What the keys that I press are meant for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum KeysAre {
    #[default]
    Commands,
    /// The field for them closed by itself while I typed, and I may not have seen that yet.
    MyWords,
}

/// Who changed what is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MovedBy {
    Me,
    /// The files are other ones.
    TheFiles,
}

impl Stamping {
    /// What the stream of `change` said that I wrote on it.
    pub(crate) fn heard(&mut self, change: &ChangeRef) -> &mut Heard {
        self.heard.entry(change.clone()).or_default()
    }

    /// The key of the field for my words, while there is one.
    pub(crate) fn field(&self) -> Option<u64> {
        self.writing.as_ref().map(|it| it.key)
    }

    /// I clicked a stamp on `place`, and `there` is what that selected.
    pub(crate) fn choose(&mut self, there: Option<There>, place: Place) {
        let is_on_both = place.old.is_some() && place.new.is_some();
        self.chosen = there.filter(|_| !is_on_both).map(|there| Chosen {
            at: Spot { place, ..there.at },
        });
    }

    /// `spot`, what `selection` selects of `code`, or what the stamp that I clicked is on, when that is what is selected.
    pub(crate) fn on_what_i_chose(&self, spot: Spot, code: &Code, selection: Selection) -> Spot {
        let is_selected = |chosen: &&Chosen| {
            let Spot {
                change,
                head,
                path,
                place,
            } = &chosen.at;
            (change, head, path) == (&spot.change, &spot.head, &spot.path)
                && stamps::selects(code, change, path, place) == Some(selection)
        };
        match self.chosen.as_ref().filter(is_selected) {
            Some(chosen) => chosen.at.clone(),
            None => spot,
        }
    }

    /// Does `does` at what I selected, or at the marked line, and brings that in sight. While the ring is about a row of the
    /// list, it does that there.
    pub(crate) fn draft(
        &mut self,
        there: Result<There, NoPlace>,
        does: Does,
    ) -> Option<ChangeEvent> {
        if let Some((change, thread)) = self.row_of_the_ring() {
            self.drafting.push(Intent::With {
                change,
                thread,
                does,
            });
            return None;
        }
        match there {
            Ok(There { at, rows, .. }) => {
                self.acts_on(rows.start);
                self.drafting.push(Intent::At { at, does });
                None
            }
            Err(why) => Some(is_no_place(why)),
        }
    }

    /// I did something at `row` of the code.
    pub(crate) fn acts_on(&mut self, row: usize) {
        let key = self.acted.map_or(0, |it| it.key) + 1;
        self.acted = Some(Acted { key, row });
    }

    /// Opens the field for my words on what I selected, or on the marked line, with the ones that are there.
    /// While one is open it stays, with what I typed: the palette offers this then too.
    pub(crate) fn write_words(&mut self, there: Result<There, NoPlace>) -> Option<ChangeEvent> {
        if self.row_of_the_ring().is_some() {
            return self.write_in_the_list();
        }
        if self.writing.is_some() {
            return None;
        }
        let There {
            at,
            rows,
            selection,
        } = match there {
            Ok(there) => there,
            Err(why) => return Some(is_no_place(why)),
        };
        let threads = self.heard.get(&at.change).map(Heard::latest);
        let standing = threads.map(|it| Standing::at(it, &at.path, &at.place));
        let were = match (self.drafting.words_at(&at), standing) {
            (Some(words), _) => words.cloned(),
            (None, Some(Standing::OnItsWay)) => return Some(self.is_on_its_way(&at.path, None)),
            (None, Some(Standing::NotSent(it))) => {
                let words = it.thread.comment.words.as_ref();
                words.map(|words| words.text.clone())
            }
            (None, Some(Standing::Nothing | Standing::Sent(_)) | None) => None,
        };
        self.acts_on(rows.start);
        self.opens_the_field(
            About::Code {
                at,
                rows,
                selection,
            },
            were,
        );
        None
    }

    fn opens_the_field(&mut self, about: About, were: Option<WrittenText>) {
        let were = were.unwrap_or_else(|| WrittenText::new(""));
        self.fields += 1;
        self.writing = Some(Writing {
            key: self.fields,
            about,
            words: were.clone(),
            were,
        });
    }

    /// The field for them has `words` now.
    pub(crate) fn words_typed(&mut self, words: WrittenText) {
        if let Some(writing) = &mut self.writing {
            writing.words = words;
        }
    }

    /// Leaves the field, and the words as they were.
    pub(crate) fn leave_the_words(&mut self) {
        self.writing = None;
    }

    /// Keeps the words in the field, when they are others than were there.
    pub(crate) fn keep_the_words(&mut self) {
        let Some(writing) = self.writing.take() else {
            return;
        };
        let words = writing.words.as_str().trim();
        if words == writing.were.as_str().trim() {
            return;
        }
        let does = match words.is_empty() {
            true => Does::SayNothing,
            false => Does::Say(WrittenText::new(words)),
        };
        self.drafting.push(match writing.about {
            About::Code { at, .. } => Intent::At { at, does },
            About::Thread { change, thread } => Intent::With {
                change,
                thread,
                does,
            },
        });
    }

    /// The field for my words goes along with what it is about. When that ends, or another place comes in front, the
    /// words are kept. `there` is what I selected, while Changes is in front, and `when_closed` what the keys are meant for when it ends now.
    pub(crate) fn follow_the_words(
        &mut self,
        there: Option<There>,
        moved_by: MovedBy,
        when_closed: KeysAre,
    ) {
        let Some(writing) = &mut self.writing else {
            return;
        };
        let About::Code {
            at,
            rows,
            selection,
        } = &mut writing.about
        else {
            // What says that they cannot be kept has them to copy. In the row of another one they would be about that.
            if self.listed.is_none() || !self.is_written_in_a_row() {
                self.closes_the_field(when_closed);
            }
            return;
        };
        let there = there.filter(|there| match moved_by {
            MovedBy::Me => there.selection == *selection,
            MovedBy::TheFiles => true,
        });
        let Some(there) = there else {
            self.closes_the_field(when_closed);
            return;
        };
        *selection = there.selection;
        *at = there.at;
        *rows = there.rows;
    }

    fn closes_the_field(&mut self, keys: KeysAre) {
        self.keys = keys;
        self.keep_the_words();
    }

    /// What the keys are meant for, in the list and on the code.
    pub(crate) fn keys(&self) -> KeysAre {
        self.keys
    }

    /// The place of the code that I write words on.
    pub(crate) fn writes_on(&self) -> Option<&Spot> {
        match &self.writing.as_ref()?.about {
            About::Code { at, .. } => Some(at),
            About::Thread { .. } => None,
        }
    }

    /// The window says for as long as the keys wait for me that they do. They were `were` before.
    pub(crate) fn says_what_the_keys_are(&self, were: KeysAre) -> Option<ChangeEvent> {
        match (were, self.keys) {
            (KeysAre::Commands, KeysAre::MyWords) => Some(ChangeEvent::Say(Toast {
                about: about_the_field(),
                // It stays until I saw it.
                tone: ToastTone::Failed,
                title: words::FIELD_CLOSED.to_owned(),
                reason: match self.is_listed() {
                    true => words::KEYS_WAIT_IN_THE_LIST,
                    false => words::KEYS_WAIT_ON_THE_CODE,
                }
                .to_owned(),
                button: None,
            })),
            (KeysAre::MyWords, KeysAre::Commands) => Some(ChangeEvent::Unsay(about_the_field())),
            (KeysAre::Commands, KeysAre::Commands) | (KeysAre::MyWords, KeysAre::MyWords) => None,
        }
    }

    /// I did something that nobody types.
    pub(crate) fn i_am_here(&mut self) {
        self.keys = KeysAre::Commands;
    }

    /// Whether the row that I write words in is there, and they can still change.
    fn is_written_in_a_row(&self) -> bool {
        let Some(Writing {
            about: About::Thread { change, thread },
            ..
        }) = &self.writing
        else {
            return false;
        };
        let it = self.thread(change, *thread);
        it.is_some_and(|it| it.thread.stands == Stands::NotSent)
    }

    /// Voice is not built, so the window says that.
    pub(crate) fn speak(&mut self) -> ChangeEvent {
        self.ring = None;
        ChangeEvent::Say(Toast {
            about: about_the_stamps(),
            tone: ToastTone::Warning,
            title: words::NO_VOICE.to_owned(),
            reason: words::WRITE_THEM.to_owned(),
            button: None,
        })
    }

    pub(crate) fn has_a_ring(&self) -> bool {
        self.ring.is_some()
    }

    /// Opens the ring about `about`.
    pub(crate) fn open_ring(&mut self, opens: Opens, about: RingAbout) {
        self.ring = Some(RingAt {
            ring: Ring::new(opens),
            about,
        });
    }

    /// Closes the ring, and does nothing.
    pub(crate) fn close_the_ring(&mut self) {
        self.ring = None;
    }

    /// Goes to the row of `thread` in the list, for a ring about it. One that was sent, or is on its way, has none: its stamp
    /// does not change.
    pub(crate) fn row_for_a_ring(&mut self, change: ChangeRef, thread: u32) -> Option<RingAbout> {
        self.changes_its_stamp(&change, thread).then(|| {
            self.be_at(ListAt::Thread {
                change: change.clone(),
                thread,
            });
            RingAbout::Thread { change, thread }
        })
    }

    fn changes_its_stamp(&self, change: &ChangeRef, thread: u32) -> bool {
        let it = self.thread(change, thread);
        it.is_some_and(|it| it.thread.stands == Stands::NotSent)
    }

    /// Closes the ring, and says which row of the list it was about.
    fn row_of_the_ring(&mut self) -> Option<(ChangeRef, u32)> {
        match self.ring.take()?.about {
            RingAbout::Code(_) => None,
            RingAbout::Thread { change, thread } => Some((change, thread)),
        }
    }

    /// Takes in what happened to the ring. The answer is what I chose in it, as its letter does it, and the ring stays until
    /// that is done: it knows what that is about.
    pub(crate) fn in_the_ring(&mut self, input: RingInput) -> Option<ChangeCommand> {
        match self.ring.as_mut()?.ring.handle(input) {
            Comes::Stays => None,
            Comes::Closes => {
                self.ring = None;
                None
            }
            Comes::Chose(chosen) => Some(chosen.command()),
        }
    }

    /// The ring goes along with what it is about, and closes when that ends or is another one. `selection` is what I
    /// selected, while Changes is in front.
    pub(crate) fn follow_the_ring(&mut self, selection: Option<Selection>, moved_by: MovedBy) {
        let Some(RingAt { ring, about }) = self.ring.take() else {
            return;
        };
        let about = match about {
            RingAbout::Code(before) => {
                let stays = |it: &Selection| match moved_by {
                    MovedBy::Me => *it == before,
                    MovedBy::TheFiles => true,
                };
                // The list comes over the code.
                let selection = selection.filter(|_| self.listed.is_none());
                selection.filter(stays).map(RingAbout::Code)
            }
            RingAbout::Thread { change, thread } => {
                let at = ListAt::Thread { change, thread };
                let is_here = self.at_in_the_list() == Some(&at);
                let ListAt::Thread { change, thread } = at else {
                    return;
                };
                let stays = is_here && self.changes_its_stamp(&change, thread);
                stays.then_some(RingAbout::Thread { change, thread })
            }
        };
        self.ring = about.map(|about| RingAt { ring, about });
    }

    /// Asks review for the next thing that I did, while I see `seen`. `head_of` says the head that the files of a change
    /// are of.
    pub(crate) fn write_on<'a>(
        &mut self,
        seen: &[ChangeRef],
        head_of: impl Fn(&ChangeRef) -> Option<&'a str>,
    ) -> Vec<ChangeEvent> {
        let heard = &self.heard;
        let steps = self
            .drafting
            .go_on(|change| Some((heard.get(change)?, head_of(change))));
        let said = steps.into_iter().map(|step| match step {
            Step::Ask(write) => ChangeEvent::WriteAsked(*write),
            Step::IsOnItsWay { path, does } => self.is_on_its_way(&path, Some(&does)),
            Step::Refused { does, error } => self.not_done(&does, &NotWritten::Refused(error)),
            Step::IsElsewhere => ChangeEvent::Say(Toast {
                about: about_the_stamps(),
                tone: ToastTone::Warning,
                title: words::NOT_TAKEN_OFF.to_owned(),
                reason: words::IS_ELSEWHERE.to_owned(),
                button: None,
            }),
            Step::StaysOnItsWay {
                history,
                asks,
                other,
            } => {
                let which = named(&self.heard, &asks, &other);
                let reason = words::of_the_stamp(which, words::GOES_TO_AN_AGENT);
                self.not_gone(history.goes, reason, asks.words())
            }
            Step::CannotSend { change, why } => {
                self.cannot_send(&change, seen, &why, Behind::Nothing)
            }
        });
        said.collect()
    }

    /// Words that are nowhere else any more have a subject of their own, so nothing that is said later takes their place.
    fn about_my_words(&mut self) -> ToastSubject {
        self.words_lost += 1;
        ToastSubject::new(format!("words:{}", self.words_lost))
    }

    /// Nothing was taken back or set again. `mine` is what I wrote that only the step has.
    fn not_gone(&mut self, goes: Goes, reason: String, mine: Option<&WrittenText>) -> ChangeEvent {
        ChangeEvent::Say(Toast {
            about: match mine {
                Some(_) => self.about_my_words(),
                None => about_the_stamps(),
            },
            tone: ToastTone::Failed,
            title: words::not_gone(goes).to_owned(),
            reason,
            button: mine.map(copies),
        })
    }

    /// What the window says about `does`, which was not done. Words that are nowhere else any more have a subject of their
    /// own, so nothing that is said later takes their place.
    fn about(&mut self, does: Option<&Does>) -> ToastSubject {
        match does {
            Some(Does::Say(_)) => self.about_my_words(),
            Some(Does::Stamp(_) | Does::SayNothing | Does::TakeOff | Does::AskAgain) | None => {
                about_the_stamps()
            }
        }
    }

    /// Review did not do `does`.
    fn not_done(&mut self, does: &Does, why: &NotWritten) -> ChangeEvent {
        self.nothing_goes_from_the_list();
        ChangeEvent::Say(Toast {
            about: self.about(Some(does)),
            tone: ToastTone::Failed,
            title: words::not_done(does).to_owned(),
            reason: words::not_written(why),
            button: copies_my_words(does),
        })
    }

    /// Nothing was done, as what stands there in the file at `path` is on its way.
    fn is_on_its_way(&mut self, path: &FilePath, does: Option<&Does>) -> ChangeEvent {
        self.nothing_goes_from_the_list();
        ChangeEvent::Say(Toast {
            about: self.about(does),
            tone: ToastTone::Warning,
            title: words::IS_ON_ITS_WAY.to_owned(),
            reason: words::on_its_way(path),
            button: does.and_then(copies_my_words),
        })
    }

    /// What I took off last in the list stays there.
    fn nothing_goes_from_the_list(&mut self) {
        if let Some(listed) = &mut self.listed {
            listed.stays();
        }
    }

    /// Takes in what came of what review was asked for last, while I see `seen`.
    pub(crate) fn was_written(
        &mut self,
        answer: Result<Wrote, NotWritten>,
        seen: &[ChangeRef],
        refusals: &mut Refusals,
    ) -> Vec<ChangeEvent> {
        let Some(asked) = self.drafting.answered(&answer, refusals) else {
            return Vec::new();
        };
        if let Ok(wrote) = &answer
            && let Some(heard) = self.heard.get_mut(asked.intent.change())
        {
            heard.answered(&asked, wrote);
        }
        let does = match asked.intent {
            Intent::Send(sends) => return self.sends_on(*sends, answer, seen),
            Intent::At { does, .. } | Intent::With { does, .. } => does,
            Intent::ForHistory {
                history,
                asks,
                other,
                ..
            } => {
                let Err(why) = answer else {
                    refusals.wrote(history, Ok(()));
                    return vec![ChangeEvent::Unsay(about_the_stamps())];
                };
                let goes = history.goes;
                let which = named(&self.heard, &asks, &other);
                let reason = words::of_the_stamp(which, &words::not_written(&why));
                let stands = refusals.of_writing(history, &why);
                refusals.wrote(history, Err(&why));
                return vec![match stands {
                    InTheWay::ForNow => {
                        let mine = match goes {
                            // The step has my words still.
                            Goes::Back => None,
                            // It may be gone by now: whatever I set meanwhile ended the redo.
                            Goes::Again => asks.words(),
                        };
                        self.not_gone(goes, words::not_now(goes, &reason), mine)
                    }
                    InTheWay::ForGood => {
                        // Those of the other one went with what is not there any more.
                        let not_there = match &why {
                            NotWritten::Refused(
                                DraftError::UnknownChange { .. } | DraftError::NoSuchComment { .. },
                            ) => other.words(),
                            NotWritten::Refused(_) | NotWritten::NotAnswered { .. } => None,
                        };
                        let mine = asks.words().or(not_there);
                        self.not_gone(goes, reason, mine)
                    }
                }];
            }
            Intent::TakeBack { .. } => return Vec::new(),
        };
        vec![match answer {
            Ok(_) => ChangeEvent::Unsay(about_the_stamps()),
            Err(why) => self.not_done(&does, &why),
        }]
    }

    /// An undo or a redo `asks` this of review. `other` is the other operation of its step.
    pub(crate) fn writes_for(&mut self, history: ForHistory, asks: Operation, other: Operation) {
        self.drafting.push(Intent::ForHistory {
            history,
            change: asks.change(),
            asks: Box::new(asks),
            other: Box::new(other),
        });
    }

    /// Takes back what `step` does, once review answered that.
    pub(crate) fn takes_back(&mut self, step: StepId) {
        self.drafting.push_back_of(step);
    }

    /// What became of the steps since this was asked last.
    pub(crate) fn news(&mut self) -> Vec<StepNews> {
        self.drafting.news()
    }

    /// Goes on with what is sent, now that the last thing it asked for is answered.
    fn sends_on(
        &mut self,
        sends: Sends,
        answer: Result<Wrote, NotWritten>,
        seen: &[ChangeRef],
    ) -> Vec<ChangeEvent> {
        let change = sends.change().clone();
        match &answer {
            Ok(Wrote::Taken { .. }) => {
                self.hold_up.remove(&change);
            }
            Err(NotWritten::Refused(DraftError::NotPlaced { comment })) => {
                let (row, comment) = (sends.row().clone(), *comment);
                self.hold_up
                    .insert(change.clone(), HoldsUp { row, comment });
            }
            Ok(_) | Err(_) => {}
        }
        let was_not_sure = self.not_sure.remove(&change).is_some();
        let left = sends.leaves_behind();
        let ended = match &answer {
            Ok(Wrote::Ended(_)) => true,
            // Then nothing is on its way either.
            Err(NotWritten::Refused(DraftError::NothingToSend | DraftError::OnlyKeep)) => {
                was_not_sure
            }
            Ok(_) | Err(_) => false,
        };
        let (next, why) = sends.answered(answer);
        let behind = match &next {
            Some(_) => Behind::Nothing,
            None => left,
        };
        if let Some(next) = next {
            self.drafting.resume(Intent::Send(Box::new(next)));
        }
        if let Some(
            CannotSend::MayBeSent { .. }
            | CannotSend::NotEnded { .. }
            | CannotSend::NotTaken {
                why: NotWritten::NotAnswered { .. },
            },
        ) = &why
        {
            self.not_sure.insert(change.clone(), LastSeen::NotOnItsWay);
        }
        // What takes its place is said after it.
        let ended = ended.then(|| ChangeEvent::Unsay(about_sending(&change)));
        let why = why.map(|why| self.cannot_send(&change, seen, &why, behind));
        ended.into_iter().chain(why).collect()
    }

    /// Takes back that something may be on its way, once it was and another window said how it ended, or once nothing is
    /// left that could be.
    pub(crate) fn what_ended_since(&mut self) -> Vec<ChangeEvent> {
        let mut ended = Vec::new();
        let heard = &self.heard;
        self.not_sure.retain(|change, last| {
            let latest = heard.get(change).map(Heard::latest);
            let Some(Threads::Ready { threads }) = latest else {
                return true;
            };
            let some = |stands: Stands| threads.iter().any(|it| it.thread.stands == stands);
            match (some(Stands::OnItsWay), *last) {
                (true, _) => *last = LastSeen::OnItsWay,
                // The stream may not have said yet that it was taken.
                (false, LastSeen::NotOnItsWay) if some(Stands::NotSent) => {}
                (false, LastSeen::NotOnItsWay | LastSeen::OnItsWay) => {
                    ended.push(ChangeEvent::Unsay(about_sending(change)));
                    return false;
                }
            }
            true
        });
        ended
    }

    /// Nothing of `change` was sent, or it is not known whether it was. I may be typing somewhere else by now, so a comment
    /// whose file cannot be read is shown in the list when I ask for it.
    fn cannot_send(
        &self,
        change: &ChangeRef,
        seen: &[ChangeRef],
        why: &CannotSend,
        behind: Behind,
    ) -> ChangeEvent {
        let named = match seen {
            [only] if only == change => Named::IsClear,
            _ => Named::ByItsBranch,
        };
        let (tone, title, reason) = words::cannot_send(change, named, why, behind);
        ChangeEvent::Say(Toast {
            about: match why {
                CannotSend::NothingToSend
                | CannotSend::OnlyKeep
                | CannotSend::StillRead
                | CannotSend::NoWorkspace => ToastSubject::new("stamps:sending"),
                CannotSend::NotTaken { .. }
                | CannotSend::Refused { .. }
                | CannotSend::MayBeSent { .. }
                | CannotSend::NotEnded { .. } => about_sending(change),
            },
            tone,
            title: title.to_owned(),
            reason,
            button: match why {
                CannotSend::NotTaken {
                    why: NotWritten::Refused(DraftError::NotPlaced { .. }),
                } => Some(ToastButton::Shows {
                    label: words::SHOW_IT,
                }),
                CannotSend::NothingToSend
                | CannotSend::OnlyKeep
                | CannotSend::StillRead
                | CannotSend::NoWorkspace
                | CannotSend::NotTaken { .. }
                | CannotSend::Refused { .. }
                | CannotSend::MayBeSent { .. }
                | CannotSend::NotEnded { .. } => None,
            },
        })
    }

    /// I want to see what a toast about `about` says, and that is of this row.
    pub(crate) fn shows(&mut self, about: &ToastSubject) -> Option<RowId> {
        let mut held = self.hold_up.iter();
        let (change, it) = held.find(|(change, _)| about_sending(change) == *about)?;
        self.shows = Some(change.clone());
        Some(it.row.clone())
    }

    /// Opens the list at what I want to see, when that is on the changes of `row`, which is in front.
    pub(crate) fn open_what_i_want_to_see(&mut self, row: Option<&RowId>) {
        let wanted = self.shows.as_ref().and_then(|it| self.hold_up.get(it));
        let Some(HoldsUp { row: of, comment }) = wanted.filter(|it| Some(&it.row) == row).cloned()
        else {
            return;
        };
        let Some(change) = self.shows.take() else {
            return;
        };
        let thread = self.thread_of(&change, comment);
        self.open_the_list(of);
        if let (Some(listed), Some(thread)) = (&mut self.listed, thread) {
            listed.be_at(ListAt::Thread { change, thread });
        }
    }

    /// I go to `row`. What I wanted to see on another one stays closed.
    pub(crate) fn goes_to(&mut self, row: Option<&RowId>) {
        let wanted = self.shows.as_ref().and_then(|it| self.hold_up.get(it));
        if wanted.map(|it| &it.row) != row {
            self.want_to_see_nothing();
        }
    }

    /// I did something else.
    pub(crate) fn want_to_see_nothing(&mut self) {
        self.shows = None;
    }

    /// The files of `change` with something of mine that was not sent, or is on its way.
    pub(crate) fn not_sent_on(&self, change: &ChangeRef) -> BTreeSet<FilePath> {
        let Some(Threads::Ready { threads }) = self.heard.get(change).map(Heard::shown) else {
            return BTreeSet::new();
        };
        let is_not_sent = |it: &&ThreadNow| match it.thread.stands {
            Stands::NotSent | Stands::OnItsWay => true,
            Stands::Sent { .. } | Stands::Resolved { .. } => false,
        };
        threads.iter().filter(is_not_sent).map(path_of).collect()
    }

    /// The thread of the comment `number` of `change`.
    fn thread_of(&self, change: &ChangeRef, number: u32) -> Option<u32> {
        let threads = self.threads(change)?.iter();
        let mut numbered = threads.filter(|it| it.thread.comment.number == number);
        numbered.next().map(|it| it.thread.id)
    }

    /// What I wrote on `change`, with every answer.
    fn threads(&self, change: &ChangeRef) -> Option<&[ThreadNow]> {
        match self.heard.get(change)?.latest() {
            Threads::Ready { threads } => Some(threads),
            Threads::Loading | Threads::NotRead => None,
        }
    }

    /// These can be sent what I write from now on.
    pub(crate) fn has_agents(&mut self, agents: Agents) {
        let is_there = |id: &SessionId| agents.sessions.iter().any(|it| it.id == *id);
        if self.to.get(&agents.row).is_some_and(|it| !is_there(it)) {
            self.to.remove(&agents.row);
        }
        self.agents = Some(agents);
    }

    /// The agents of `row`, when it is the one that they are known of.
    fn agents_of(&self, row: Option<&RowId>) -> Option<&Agents> {
        self.agents.as_ref().filter(|it| Some(&it.row) == row)
    }

    /// Sends what was not sent of `changes`, which are those of `row`.
    pub(crate) fn send(&mut self, row: Option<&RowId>, changes: &[ChangeRef]) {
        let Some(row) = row else {
            return;
        };
        self.keep_the_words();
        self.i_am_in_the_list();
        if self.drafting.sends_last(row) {
            return;
        }
        let agents = self.agents_of(Some(row));
        let to = agents.and_then(|it| it.address_of(self.to.get(row)));
        if let Some(sends) = Sends::new(row.clone(), changes, to) {
            self.drafting.push(Intent::Send(Box::new(sends)));
        }
    }

    /// Sends what is on the changes of `row` to `session` from now on, or to the workspace.
    pub(crate) fn send_to(&mut self, row: &RowId, session: Option<SessionId>) {
        match session {
            Some(session) => self.to.insert(row.clone(), session),
            None => self.to.remove(row),
        };
        self.i_am_in_the_list();
    }

    /// I clicked something in the list.
    fn i_am_in_the_list(&mut self) {
        if let Some(listed) = &mut self.listed {
            listed.i_am_here();
        }
    }

    pub(crate) fn is_listed(&self) -> bool {
        self.listed.is_some()
    }

    /// Opens the list of what is on the changes of `row`.
    pub(crate) fn open_the_list(&mut self, row: RowId) {
        self.keep_the_words();
        self.listed = Some(Listed::new(row));
    }

    /// Closes it, and keeps the words that I write in it.
    pub(crate) fn close_the_list(&mut self) {
        self.listed = None;
    }

    /// Closes the list when it is not of `row`, the one that I see the changes of.
    pub(crate) fn stays_at(&mut self, row: Option<&RowId>) {
        if self.listed.as_ref().is_some_and(|it| Some(&it.row) != row) {
            self.close_the_list();
        }
    }

    pub(crate) fn step(&mut self, rows: &[ListRow], toward: Toward) {
        if self.writing.is_none()
            && let Some(listed) = &mut self.listed
        {
            listed.step(rows, toward);
        }
    }

    /// Goes to `at` in the list.
    pub(crate) fn be_at(&mut self, at: ListAt) {
        self.keep_the_words();
        if let Some(listed) = &mut self.listed {
            listed.be_at(at);
        }
    }

    /// Whether another row came under me in the list, so the key I press now is meant for the one that went.
    pub(crate) fn has_another_under_me(&mut self) -> bool {
        let listed = self.listed.as_mut();
        listed.is_some_and(Listed::has_another_under_me)
    }

    /// Where I am in the list.
    pub(crate) fn at_in_the_list(&self) -> Option<&ListAt> {
        self.listed.as_ref()?.at.as_ref()
    }

    /// Shows what is resolved, or hides it.
    pub(crate) fn toggle_the_resolved(&mut self) {
        if let Some(listed) = &mut self.listed {
            listed.resolved = listed.resolved.toggled();
        }
    }

    /// Takes off what I am at in the list, or resolves it. For one that is resolved it asks again.
    pub(crate) fn take_off_in_the_list(&mut self) {
        let Some((change, thread)) = self.thread_in_the_list() else {
            return;
        };
        let is_resolved = matches!(thread.thread.stands, Stands::Resolved { .. });
        let does = match is_resolved {
            true => Does::AskAgain,
            false => Does::TakeOff,
        };
        let thread = thread.thread.id;
        if let Some(listed) = &mut self.listed {
            listed.takes_off();
        }
        self.drafting.push(Intent::With {
            change,
            thread,
            does,
        });
    }

    fn thread_in_the_list(&self) -> Option<(ChangeRef, &ThreadNow)> {
        let ListAt::Thread { change, thread } = self.at_in_the_list()? else {
            return None;
        };
        let it = self.thread(change, *thread)?;
        Some((change.clone(), it))
    }

    /// The thread `id` of `change`.
    pub(crate) fn thread(&self, change: &ChangeRef, id: u32) -> Option<&ThreadNow> {
        let mut threads = self.threads(change)?.iter();
        threads.find(|it| it.thread.id == id)
    }

    /// Opens the field for my words in the row that I am at.
    pub(crate) fn write_in_the_list(&mut self) -> Option<ChangeEvent> {
        if self.writing.is_some() {
            return None;
        }
        let (change, it) = self.thread_in_the_list()?;
        let id = it.thread.id;
        let were = match &it.thread.stands {
            Stands::NotSent => it.thread.comment.words.as_ref().map(|it| it.text.clone()),
            Stands::OnItsWay => {
                let path = path_of(it);
                return Some(self.is_on_its_way(&path, None));
            }
            Stands::Sent { .. } | Stands::Resolved { .. } => {
                return Some(ChangeEvent::Say(Toast {
                    about: about_the_stamps(),
                    tone: ToastTone::Warning,
                    title: words::WAS_SENT.to_owned(),
                    reason: words::SENT_STAYS.to_owned(),
                    button: None,
                }));
            }
        };
        let were = match self.drafting.words_of(&change, id) {
            Some(words) => words.cloned(),
            None => were,
        };
        self.opens_the_field(About::Thread { change, thread: id }, were);
        None
    }

    /// What the window says of what I wrote on `changes`, those of `row`: the list among it, while that is open.
    pub(crate) fn view(
        &mut self,
        row: Option<&RowId>,
        changes: &[(ChangeRef, String, Vec<FilePath>)],
    ) -> StampsView {
        let nothing = Threads::Loading;
        let on_changes = changes.iter().map(|(change, name, files)| OnChange {
            change,
            name: name.clone(),
            threads: self.heard.get(change).map_or(&nothing, Heard::shown),
            files: files.clone(),
            holds_up: self.hold_up.get(change).map(|it| it.comment),
        });
        let on_changes: Vec<OnChange<'_>> = on_changes.collect();
        let agents = self.agents_of(row);
        let sessions = agents.map_or(&[][..], |it| it.sessions.as_slice());
        let mut said = StampsView {
            ring: self.ring.as_ref().map(|it| it.ring),
            ..StampsView::default()
        };
        let mut can_send = false;
        for on in &on_changes {
            let Threads::Ready { threads } = on.threads else {
                continue;
            };
            for it in threads {
                said.are_there = true;
                can_send |= matches!(it.thread.stands, Stands::NotSent | Stands::OnItsWay);
                match it.thread.stands {
                    Stands::NotSent => {}
                    Stands::OnItsWay => {
                        said.on_their_way += 1;
                        continue;
                    }
                    Stands::Sent { .. } | Stands::Resolved { .. } => continue,
                }
                said.not_sent += 1;
                let path = path_of(it);
                let is_it = |it: &&mut StampedFile| it.repository == on.name && it.path == path;
                match said.in_files.iter_mut().find(is_it) {
                    Some(file) => file.not_sent += 1,
                    None => said.in_files.push(StampedFile {
                        repository: on.name.clone(),
                        path,
                        not_sent: 1,
                    }),
                }
            }
        }
        let Some(fold) = self.listed.as_ref().map(|it| it.resolved) else {
            return said;
        };
        let rows = list::rows(&on_changes, sessions, fold);
        let workspace = agents.and_then(|it| it.workspace.clone());
        let to = row.and_then(|row| self.to.get(row));
        let picked = |it: &komrade_hq_shell::SessionName| match to == Some(&it.id) {
            true => Picked::Yes,
            false => Picked::No,
        };
        let can_get_it = |it: &&komrade_hq_shell::SessionName| {
            agents.is_some_and(|agents| agents.address_of(Some(&it.id)).is_some())
        };
        let sessions = sessions.iter().filter(can_get_it);
        let sessions = sessions.map(|it| (it.clone(), picked(it))).collect();
        let at = self.listed.as_mut().and_then(|it| it.settle(&rows));
        let words = self
            .writing
            .as_ref()
            .and_then(|writing| match &writing.about {
                About::Code { .. } => None,
                About::Thread { change, thread } => Some(ListWords {
                    change: change.clone(),
                    thread: *thread,
                    key: writing.key,
                    words: writing.words.clone(),
                }),
            });
        said.list = Some(StampList {
            rows,
            at,
            can_send,
            workspace,
            sessions,
            words,
        });
        said
    }

    /// Puts what I wrote on the code of `changes` into `files`, which the window shows, and the field for my words.
    pub(crate) fn show(&self, changes: &[ChangeRef], files: &mut FilesView) {
        let changes = changes.iter();
        let stamps = changes.filter_map(|change| Some((change, self.heard.get(change)?)));
        let stamps = stamps.flat_map(|(change, heard)| {
            let threads = match heard.shown() {
                Threads::Ready { threads } => threads.as_slice(),
                Threads::Loading | Threads::NotRead => &[],
            };
            let on_the_code = threads.iter();
            on_the_code.filter_map(|it| StampView::of(change, it))
        });
        let stamps: Vec<StampView> = stamps.collect();
        if *files.stamps != *stamps {
            files.stamps = stamps.into();
        }
        files.acted = self.acted;
        files.words = self
            .writing
            .as_ref()
            .and_then(|writing| match &writing.about {
                About::Code {
                    rows, selection, ..
                } => Some(WordsField {
                    key: writing.key,
                    words: writing.words.clone(),
                    rows: rows.clone(),
                    side: selection.side(),
                }),
                About::Thread { .. } => None,
            });
    }
}

/// What names what the window says of a field for my words that closed by itself.
pub(crate) fn about_the_field() -> ToastSubject {
    ToastSubject::new("stamps:field")
}

/// What names what the window says of the stamps.
fn about_the_stamps() -> ToastSubject {
    ToastSubject::new("stamps")
}

/// What names what the window says of sending what I wrote on `change`.
fn about_sending(change: &ChangeRef) -> ToastSubject {
    ToastSubject::new(format!("stamps:sending:{change}"))
}

/// What the window says when nothing was set, as what I selected is no place for a stamp.
fn is_no_place(why: NoPlace) -> ChangeEvent {
    ChangeEvent::Say(Toast {
        about: about_the_stamps(),
        tone: ToastTone::Warning,
        title: words::NOT_SET.to_owned(),
        reason: words::no_place(why).to_owned(),
        button: None,
    })
}

/// The button that copies the words that `does` was to keep.
fn copies_my_words(does: &Does) -> Option<ToastButton> {
    match does {
        Does::Say(words) => Some(copies(words)),
        Does::Stamp(_) | Does::SayNothing | Does::TakeOff | Does::AskAgain => None,
    }
}

/// What a step is about, of which `asks` is the one operation and `other` the other one: as I see it, and as it was when it
/// is not there.
fn named(
    heard: &BTreeMap<ChangeRef, Heard>,
    asks: &Operation,
    other: &Operation,
) -> Option<String> {
    let number = asks.comment()?;
    let there = match heard.get(&asks.change()).map(Heard::latest) {
        Some(Threads::Ready { threads }) => {
            threads.iter().find(|it| it.thread.comment.number == number)
        }
        Some(Threads::Loading | Threads::NotRead) | None => None,
    };
    if let Some(there) = there {
        return Some(words::stamp_and_place(&there.thread, Some(&there.sits)));
    }
    let thread = asks.thread().or(other.thread())?;
    Some(words::stamp_and_place(thread, None))
}

fn copies(words: &WrittenText) -> ToastButton {
    ToastButton::Copies(CopyButton {
        label: words::COPY_MY_WORDS,
        copies: words.as_str().to_owned(),
        what: Copied::MyWords,
    })
}
