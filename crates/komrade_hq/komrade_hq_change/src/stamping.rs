//! What I write on the code of the changes of a window: the stamps and the words that review said, what I do with them that
//! it has not answered yet, and the field for my words.
//!
//! [`ChangeState`](crate::ChangeState) holds it, and says where I am: what a stamp would be on now, and which head the code
//! is of.

use std::collections::BTreeMap;
use std::ops::Range;

use komrade_hq_shell::{ChangeRef, CopyButton, FilePath, RowId, Toast, ToastSubject, ToastTone};
use komrade_kernel::SessionId;
use komrade_review_api::{DraftError, Place, Stands, ThreadNow, Threads, WrittenText};

use crate::drafting::{Does, Drafting, Heard, Intent, NotWritten, Spot, Step, Wrote, path_of};
use crate::list::{
    self, Agents, ListAt, ListRow, ListWords, Listed, OnChange, Picked, StampList, StampedFile,
    StampsView, Toward,
};
use crate::selection::Selection;
use crate::sending::{CannotSend, Sends};
use crate::stamps::{self, NoPlace, StampView, Standing};
use crate::state::ChangeEvent;
use crate::view::{Acted, Code, FilesView, WordsField};
use crate::words;

/// What I write on the code of the changes of a window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Stamping {
    /// What I wrote on each change, as far as its stream said it.
    heard: BTreeMap<ChangeRef, Heard>,
    /// What I did that review has not answered yet.
    drafting: Drafting,
    /// The words that I write.
    writing: Option<Writing>,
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
    /// The session that I picked to send them to.
    to: Option<SessionId>,
    /// The comments whose file could not be read when their change was to be sent, by their numbers.
    hold_up: BTreeMap<ChangeRef, u32>,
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

    /// Does `does` at what I selected, or at the marked line, and brings that in sight.
    pub(crate) fn draft(
        &mut self,
        there: Result<There, NoPlace>,
        does: Does,
    ) -> Option<ChangeEvent> {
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
    /// words are kept. `there` is what I selected, while Changes is in front.
    pub(crate) fn follow_the_words(&mut self, there: Option<There>, moved_by: MovedBy) {
        let Some(writing) = &mut self.writing else {
            return;
        };
        let About::Code {
            at,
            rows,
            selection,
        } = &mut writing.about
        else {
            if self.listed.is_none() {
                self.keep_the_words();
            }
            return;
        };
        let there = there.filter(|there| match moved_by {
            MovedBy::Me => there.selection == *selection,
            MovedBy::TheFiles => true,
        });
        let Some(there) = there else {
            self.keep_the_words();
            return;
        };
        *selection = there.selection;
        *at = there.at;
        *rows = there.rows;
    }

    /// Asks review for the next thing that I did. `head_of` says the head that the files of a change are of.
    pub(crate) fn write_on<'a>(
        &mut self,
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
            Step::CannotSend { change, why } => self.cannot_send(&change, &why),
        });
        said.collect()
    }

    /// What the window says about `does`, which was not done. Words that are nowhere else any more have a subject of their
    /// own, so nothing that is said later takes their place.
    fn about(&mut self, does: Option<&Does>) -> ToastSubject {
        match does {
            Some(Does::Say(_)) => {
                self.words_lost += 1;
                ToastSubject::new(format!("words:{}", self.words_lost))
            }
            Some(Does::Stamp(_) | Does::SayNothing | Does::TakeOff | Does::AskAgain) | None => {
                about_the_stamps()
            }
        }
    }

    /// Review did not do `does`.
    fn not_done(&mut self, does: &Does, why: &NotWritten) -> ChangeEvent {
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
        ChangeEvent::Say(Toast {
            about: self.about(does),
            tone: ToastTone::Warning,
            title: words::IS_ON_ITS_WAY.to_owned(),
            reason: words::on_its_way(path),
            button: does.and_then(copies_my_words),
        })
    }

    /// Takes in what came of what review was asked for last.
    pub(crate) fn was_written(&mut self, answer: Result<Wrote, NotWritten>) -> Option<ChangeEvent> {
        let asked = self.drafting.answered()?;
        if let Ok(wrote) = &answer
            && let Some(heard) = self.heard.get_mut(asked.intent.change())
        {
            heard.answered(&asked, wrote);
        }
        let does = match asked.intent {
            Intent::Send(sends) => return self.sends_on(*sends, answer),
            Intent::At { does, .. } | Intent::With { does, .. } => does,
        };
        Some(match answer {
            Ok(_) => ChangeEvent::Unsay(about_the_stamps()),
            Err(why) => self.not_done(&does, &why),
        })
    }

    /// Goes on with what is sent, now that the last thing it asked for is answered.
    fn sends_on(&mut self, sends: Sends, answer: Result<Wrote, NotWritten>) -> Option<ChangeEvent> {
        let change = sends.change().clone();
        let ended = matches!(answer, Ok(Wrote::Ended(_)));
        let (next, why) = sends.answered(answer);
        if let Some(next) = next {
            self.drafting.resume(Intent::Send(Box::new(next)));
        }
        match why {
            Some(why) => Some(self.cannot_send(&change, &why)),
            None => ended.then(|| ChangeEvent::Unsay(about_sending(&change))),
        }
    }

    /// Nothing of `change` was sent, or it is not known whether it was. A comment whose file cannot be read is shown in the
    /// list, where I can take it off.
    fn cannot_send(&mut self, change: &ChangeRef, why: &CannotSend) -> ChangeEvent {
        if let CannotSend::NotTaken {
            why: NotWritten::Refused(DraftError::NotPlaced { comment }),
        } = why
        {
            self.hold_up.insert(change.clone(), *comment);
            let thread = self.thread_of(change, *comment);
            if let (Some(thread), Some(agents)) = (thread, &self.agents) {
                let listed = self
                    .listed
                    .get_or_insert_with(|| Listed::new(agents.row.clone()));
                listed.at = Some(ListAt::Thread {
                    change: change.clone(),
                    thread,
                });
            }
        }
        let (tone, title, reason) = words::cannot_send(change, why);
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
            button: None,
        })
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
        self.to = self.to.take().filter(is_there);
        self.agents = Some(agents);
    }

    /// The agents of `row`, when it is the one that they are known of.
    fn agents_of(&self, row: Option<&RowId>) -> Option<&Agents> {
        self.agents.as_ref().filter(|it| Some(&it.row) == row)
    }

    /// Sends what was not sent of `changes`, which are those of `row`.
    pub(crate) fn send(&mut self, row: Option<&RowId>, changes: &[ChangeRef]) {
        let agents = self.agents_of(row);
        let to = agents.and_then(|it| it.address_of(self.to.as_ref()));
        self.hold_up.clear();
        self.keep_the_words();
        if let Some(sends) = Sends::new(changes, to) {
            self.drafting.push(Intent::Send(Box::new(sends)));
        }
    }

    /// Sends to `session` from now on, or to the workspace.
    pub(crate) fn send_to(&mut self, session: Option<SessionId>) {
        self.to = session;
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
            listed.at = Some(at);
        }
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
            holds_up: self.hold_up.get(change).copied(),
        });
        let on_changes: Vec<OnChange<'_>> = on_changes.collect();
        let agents = self.agents_of(row);
        let sessions = agents.map_or(&[][..], |it| it.sessions.as_slice());
        let mut said = StampsView::default();
        let mut can_send = false;
        for on in &on_changes {
            let Threads::Ready { threads } = on.threads else {
                continue;
            };
            for it in threads {
                said.are_there = true;
                can_send |= matches!(it.thread.stands, Stands::NotSent | Stands::OnItsWay);
                if it.thread.stands != Stands::NotSent {
                    continue;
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
        let picked = |it: &komrade_hq_shell::SessionName| match self.to.as_ref() == Some(&it.id) {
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
            .and_then(|writing| match writing.about {
                About::Code { .. } => None,
                About::Thread { .. } => Some(ListWords {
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
fn copies_my_words(does: &Does) -> Option<CopyButton> {
    match does {
        Does::Say(words) => Some(CopyButton {
            label: words::COPY_MY_WORDS,
            copies: words.as_str().to_owned(),
        }),
        Does::Stamp(_) | Does::SayNothing | Does::TakeOff | Does::AskAgain => None,
    }
}
