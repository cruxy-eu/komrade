//! What I write on the code of the changes of a window: the stamps and the words that review said, what I do with them that
//! it has not answered yet, and the field for my words.
//!
//! [`ChangeState`](crate::ChangeState) holds it, and says where I am: what a stamp would be on now, and which head the code
//! is of.

mod answers;
mod finishing;
mod in_the_list;
mod under_the_ring;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use komrade_hq_shell::{
    ChangeRef, Copied, CopyButton, FilePath, Goes, RowId, StepId, Toast, ToastButton, ToastSubject,
    ToastTone,
};
use komrade_kernel::{Address, SessionId};
use komrade_review_api::{DraftError, Place, Stands, ThreadNow, Threads, WrittenText};

use crate::answers::Talk;
use crate::drafting::{
    Does, Drafting, Heard, Intent, Mailed, NotWritten, Spot, Step, Wrote, path_of,
};
use crate::finishing::Finishing;
use crate::list::{
    self, Agents, ListAt, ListWords, Listed, OnChange, Picked, StampList, StampedFile, StampsView,
};
use crate::selection::Selection;
use crate::sending::{Behind, CannotSend, Sends};
use crate::stamps::{self, NoPlace, StampView, Standing};
use crate::state::ChangeEvent;
use crate::undoing::{ForHistory, InTheWay, Operation, Refusals, StepNews};
use crate::view::{Acted, Code, FilesView, Missing, WordsField};
use crate::words::{self, Named};

pub(crate) use under_the_ring::RingAbout;
use under_the_ring::RingAt;

/// A change of the shown row, as the window has it.
pub(crate) struct ShownChange {
    pub(crate) change: ChangeRef,
    /// What it is called among the others.
    pub(crate) name: String,
    /// Its files in the order that the code shows them, while the list is open.
    pub(crate) files: Vec<FilePath>,
    /// Why there are none to show.
    pub(crate) missing: Option<Missing>,
}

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
    /// The numbers of the comments whose file could not be read when their change was to be sent, so nothing of it was.
    hold_up: BTreeMap<ChangeRef, u32>,
    /// The changes of which I was told that something may be on its way.
    not_sure: BTreeMap<ChangeRef, LastSeen>,
    /// The one of them that I want to see in the list, until its row is in front.
    shows: Option<ChangeRef>,
    ring: Option<RingAt>,
    /// The reviews that I finish, with the strip for one of them.
    finishing: Finishing,
    /// The comment whose answer is open under its line, by its change and its number.
    answer: Option<(ChangeRef, u32)>,
}

/// Whether anything of a change was on its way when its stream last said how that stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LastSeen {
    NotOnItsWay,
    OnItsWay,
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
        let on_the_code = self.writing.as_ref().map(|it| it.key);
        on_the_code.or(self.finishing.field())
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
            if does == Does::TakeOff {
                self.i_take_off_what_i_am_at();
            }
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
        let comment = match standing {
            Some(Standing::NotSent(it)) => Some(it.thread.comment.number),
            Some(Standing::Nothing | Standing::OnItsWay | Standing::Sent(_)) | None => None,
        };
        let were = match (self.drafting.words_at(&at, comment), standing) {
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
        let were = writing.were.clone();
        let does = match words.is_empty() {
            true => Does::SayNothing { were },
            false => Does::Say {
                words: WrittenText::new(words),
                were,
            },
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

    /// Asks review for the next thing that I did, while I see `seen`. `head_of` says the head that the files of a change
    /// are of, and `says_more` whether the stream of one still says what is new.
    pub(crate) fn write_on<'a>(
        &mut self,
        seen: &[ChangeRef],
        head_of: impl Fn(&ChangeRef) -> Option<&'a str>,
        says_more: impl Fn(&ChangeRef) -> bool,
    ) -> Vec<ChangeEvent> {
        let heard = &self.heard;
        let steps = self.drafting.go_on(
            |change| Some((heard.get(change)?, head_of(change))),
            says_more,
        );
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
                let which = named_in_a_step(&self.heard, &asks, &other);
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
            Some(Does::Say { .. }) => self.about_my_words(),
            Some(Does::Stamp(_) | Does::SayNothing { .. } | Does::TakeOff | Does::AskAgain)
            | None => about_the_stamps(),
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
        let button = does.and_then(copies_my_words);
        ChangeEvent::Say(Toast {
            about: self.about(does),
            tone: match button {
                // My words are nowhere else, and a warning goes by itself.
                Some(_) => ToastTone::Failed,
                None => ToastTone::Warning,
            },
            title: words::IS_ON_ITS_WAY.to_owned(),
            reason: words::on_its_way(path),
            button,
        })
    }

    /// Takes in what came of what review was asked for last, while I see `seen`.
    pub(crate) fn was_written(
        &mut self,
        answer: Result<Wrote, NotWritten>,
        seen: &[ChangeRef],
        refusals: &mut Refusals,
        gone: &BTreeSet<ChangeRef>,
    ) -> Vec<ChangeEvent> {
        let Some(asked) = self.drafting.answered(&answer, refusals, gone) else {
            return Vec::new();
        };
        if let Ok(wrote) = &answer
            && let Some(heard) = self.heard.get_mut(asked.intent.change())
        {
            heard.answered(&asked, wrote);
        }
        let does = match asked.intent {
            Intent::Send(sends) => return self.sends_on(*sends, answer, seen),
            Intent::Finish { finish, along } => {
                return self.was_finished(*finish, *along, &answer, seen);
            }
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
                let which = named_in_a_step(&self.heard, &asks, &other);
                let reason = words::of_the_stamp(which, &words::not_written(&why));
                let stands = refusals.of_writing(history, &why, gone);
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
                                DraftError::UnknownChange { .. }
                                | DraftError::NoSuchComment { .. }
                                | DraftError::SaysAnother { .. },
                            ) => other.words(),
                            NotWritten::Refused(_) | NotWritten::NotAnswered { .. } => None,
                        };
                        let mine = match goes {
                            // What I wrote last, and not what stood there before it.
                            Goes::Back => not_there.or(asks.words()),
                            Goes::Again => asks.words().or(not_there),
                        };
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
                self.hold_up.insert(change.clone(), *comment);
            }
            Ok(_) | Err(_) => {}
        }
        let nobody = match &answer {
            Ok(Wrote::Mailed(Mailed::Sent { nobody_reads, .. })) => nobody_reads.clone(),
            Ok(_) | Err(_) => None,
        };
        let nobody = nobody.map(|reason| {
            ChangeEvent::Say(Toast {
                about: ToastSubject::new(format!("stamps:unread:{change}")),
                tone: ToastTone::Warning,
                title: words::NOBODY_READS.to_owned(),
                reason: words::of_change(&change, named(&change, seen), reason),
                button: None,
            })
        });
        let no_room = match &answer {
            Ok(Wrote::Mailed(Mailed::Sent { .. } | Mailed::Damaged)) => sends.had_no_room(),
            Ok(_) | Err(_) => None,
        };
        let no_room = no_room.map(|left| {
            let about = ToastSubject::new(format!("stamps:no-room:{change}"));
            match left {
                0 => ChangeEvent::Unsay(about),
                left => ChangeEvent::Say(Toast {
                    about,
                    tone: ToastTone::Warning,
                    title: words::NO_ROOM.to_owned(),
                    reason: words::of_change(&change, named(&change, seen), words::wait(left)),
                    button: None,
                }),
            }
        });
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
        let said = ended.into_iter().chain(nobody).chain(no_room);
        said.chain(why).collect()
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
        let named = named(change, seen);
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

    /// I want to see what a toast about `about` says, and that is of this change.
    pub(crate) fn shows(&mut self, about: &ToastSubject) -> Option<ChangeRef> {
        let mut held = self.hold_up.keys();
        let change = held.find(|change| about_sending(change) == *about)?;
        self.shows = Some(change.clone());
        self.shows.clone()
    }

    /// Opens the list at what I want to see, when that is on one of `changes`, those of `row`, which is in front.
    pub(crate) fn open_what_i_want_to_see(&mut self, row: &RowId, changes: &[ChangeRef]) {
        let Some(change) = self.shows.take_if(|it| changes.contains(it)) else {
            return;
        };
        let Some(comment) = self.hold_up.get(&change).copied() else {
            return;
        };
        let thread = self.thread_of(&change, comment);
        self.open_the_list(row.clone());
        if let (Some(listed), Some(thread)) = (&mut self.listed, thread) {
            listed.be_at(ListAt::Thread { change, thread });
        }
    }

    /// I go to a row with `changes`. What I wanted to see on another one stays closed.
    pub(crate) fn goes_to(&mut self, changes: &[ChangeRef]) {
        if self.shows.as_ref().is_some_and(|it| !changes.contains(it)) {
            self.want_to_see_nothing();
        }
    }

    /// Whether what I want to see is on one of `changes`.
    pub(crate) fn wants_to_see_one_of(&self, changes: &[ChangeRef]) -> bool {
        self.shows.as_ref().is_some_and(|it| changes.contains(it))
    }

    /// `change` is not listed, so what I wanted to see on it stays closed, also when it is listed again.
    pub(crate) fn cannot_see(&mut self, change: &ChangeRef) {
        self.shows.take_if(|it| it == change);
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

    /// Who gets what I send from `row`. None when no workspace is there.
    fn goes_to_whom(&self, row: Option<&RowId>) -> Option<Address> {
        let agents = self.agents_of(row)?;
        agents.address_of(row.and_then(|row| self.to.get(row)))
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
        let to = self.goes_to_whom(Some(row));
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

    /// What the window says of what I wrote on `changes`, those of `row`: the list among it, while that is open.
    pub(crate) fn view(&mut self, row: Option<&RowId>, changes: &[ShownChange]) -> StampsView {
        let nothing = Threads::Loading;
        let on_changes = changes.iter().map(|shown| OnChange {
            change: &shown.change,
            name: shown.name.clone(),
            threads: self.heard.get(&shown.change).map_or(&nothing, Heard::shown),
            files: shown.files.clone(),
            missing: shown.missing,
            holds_up: self.hold_up.get(&shown.change).copied(),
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
                match Talk::of(&it.thread) {
                    Talk::WaitsForMe => said.answered += 1,
                    Talk::Nothing | Talk::MineNotSent | Talk::MineOnItsWay | Talk::WithTheAgent => {
                    }
                }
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
        self.show_the_answer(files);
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

/// How a toast about `change` names it while I see `seen`.
fn named(change: &ChangeRef, seen: &[ChangeRef]) -> Named {
    match seen {
        [only] if only == change => Named::IsClear,
        _ => Named::ByItsBranch,
    }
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
        Does::Say { words, .. } => Some(copies(words)),
        Does::Stamp(_) | Does::SayNothing { .. } | Does::TakeOff | Does::AskAgain => None,
    }
}

/// What a step is about, of which `asks` is the one operation and `other` the other one: as I see it, and as it was when it
/// is not there.
fn named_in_a_step(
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
