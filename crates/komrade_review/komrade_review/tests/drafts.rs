//! Scenarios about my draft on a change: its log is loaded, a comment waits for its file, and each new head has the
//! threads placed again.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use common::{HEAD, NEXT_HEAD, Scene};
use komrade_kernel::RequestId;
use komrade_review::{
    BaseRead, BranchName, Caller, ChangeDiff, ChangeFiles, ChangeHead, ChangeId, ChangeMarks,
    ChangeThreads, ChangeUpdate, CommentError, CommentId, CommitId, CommitRange, DiffNotSaved,
    DiffState, DraftAnswer, DraftError, DraftRequest, FileAtHead, FileOf, FinishError,
    FinishedReview, Given, Input, KeptDiff, KeptReviewLog, ListedReviewLog, ListedReviewLogs,
    LoadedChangeMarks, Looked, NamedThread, OnThePlace, Output, PatchUpTo, ReadError, Request,
    Review, ReviewConfig, ReviewEvent, ReviewId, ReviewLog, ReviewLogNotLoaded, ReviewLogNotSaved,
    ReviewLogSummary, ReviewedDiff, Says, SendingEnded, SinceVerdict, Stamp, StampKind, Stands,
    Suggestion, TakeError, Thread, ThreadId, Ticket, Verdict, Words,
};
use komrade_review_diff::{Columns, LineRange, Placed, Sided, Span};

const BASE: &str = "0000000000000000000000000000000000000000";
const OLD: &str = "one();\nold();\ntwo();\n";
const NEW: &str = "one();\nnew();\ntwo();\nthree();\n";

/// The patch of `a.rs`, whatever its text at the head is: only its old lines are read out of it.
const PATCH: &str = "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -1,3 +1,4 @@
 one();
-old();
+new();
 two();
+three();
";

fn commit(id: &str) -> CommitId {
    CommitId::new(id).unwrap()
}

fn range(head: &str) -> CommitRange {
    CommitRange {
        base: commit(BASE),
        head: commit(head),
    }
}

fn line(start: u32) -> Sided<Span> {
    Sided::New(Span {
        lines: LineRange { start, count: 1 },
        columns: None,
    })
}

fn add(place: Sided<Span>, kind: StampKind) -> DraftRequest {
    DraftRequest::AddComment {
        path: "a.rs".to_owned(),
        place,
        head: commit(HEAD),
        says: Says::Stamp(Stamp::from(kind)),
        saw: OnThePlace::Nothing,
    }
}

fn add_at(head: &str, start: u32) -> DraftRequest {
    DraftRequest::AddComment {
        path: "a.rs".to_owned(),
        place: line(start),
        head: commit(head),
        says: Says::Stamp(Stamp::from(StampKind::Why)),
        saw: OnThePlace::Nothing,
    }
}

fn send() -> DraftRequest {
    DraftRequest::TakeCommentsToSend {
        request: RequestId::new("r-00000001").unwrap(),
        to: Some("komrade/one".parse().unwrap()),
    }
}

/// Where a checkout has the branch, and where it has it next.
const LOCAL_HEAD: &str = "3333333333333333333333333333333333333333";
const NEXT_LOCAL_HEAD: &str = "4444444444444444444444444444444444444444";

/// [`NEW`] with a line that was not pushed.
const HERE: &str = "one();\nnew();\nhere();\ntwo();\nthree();\n";

/// The store keeps one log, which says nothing that review has to know.
fn listed(log: KeptReviewLog) -> Input {
    let says = Some(ReviewLogSummary::default());
    Input::ReviewLogsListed(ListedReviewLogs {
        logs: vec![ListedReviewLog { log, says }],
        nameless: 0,
    })
}

/// The store keeps `log`, of a change that is there.
fn listed_as(log: &ReviewLog) -> Input {
    Input::ReviewLogsListed(ListedReviewLogs {
        logs: vec![ListedReviewLog {
            log: KeptReviewLog {
                change: log.change().clone(),
                gone_since: None,
            },
            says: Some(ReviewLogSummary::of(log)),
        }],
        nameless: 0,
    })
}

/// Finishes a review, with a request that none before it had.
fn finish(verdict: Verdict, words: Option<&str>, head: &str) -> DraftRequest {
    static LAST: AtomicU32 = AtomicU32::new(0);
    let number = LAST.fetch_add(1, Ordering::Relaxed);
    DraftRequest::Finish {
        request: RequestId::new(&format!("f-{number:08}")).unwrap(),
        verdict,
        words: words.map(|it| Words::new(it, Given::Typed).unwrap()),
        on: range(head),
    }
}

/// [`NEW`] with a line above it.
const MOVED: &str = "zero();\none();\nnew();\ntwo();\nthree();\n";

type Answer = Result<DraftAnswer, DraftError>;

/// Review with one change that has a pull request, and an edge that does what review asks for.
struct Desk {
    review: Review,
    change: ChangeId,
    /// What the clones have at a commit and a path. A commit that is not in it cannot be read.
    files: BTreeMap<(CommitId, String), FileAtHead>,
    store: Result<Option<ReviewLog>, ReviewLogNotLoaded>,
    /// How often the store was asked, and which files the clones were asked for.
    loads: usize,
    reads: Vec<FileOf>,
    answers: Vec<Answer>,
    asked: u64,
    clones: Clones,
    saves: Saves,
    minute: i64,
    /// What was noted of the logs that are kept, and which was removed.
    noted: Vec<Output>,
    /// What the followers were told of the threads: the number of each comment, with where it is.
    told: Vec<Vec<(u32, Option<Placed>)>>,
    /// How many threads wait for me, each time that review said so.
    answered: Vec<usize>,
    /// What review had done for a review that I finish, in that order.
    steps: Vec<Step>,
    diffs: Diffs,
    marks: Marks,
    /// The marks, as review handed them over last, and as they are kept.
    marked: Option<ChangeMarks>,
    kept_marks: Option<ChangeMarks>,
}

/// One thing that is done for a finished review.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    ReadDiff,
    KeepDiff(DiffState),
    /// The log, with so many reviews in it.
    KeepLog(usize),
    KeepMarks,
    Say(Verdict),
    Answer,
}

/// What becomes of the diff of a review.
#[derive(Clone, Copy)]
enum Diffs {
    Kept,
    NotKept,
    /// The clones cannot read it.
    NotRead,
    /// They stopped reading it.
    TooLarge,
    /// The store does not answer.
    Waiting,
}

/// What becomes of marks that are to be kept.
#[derive(Clone, Copy, PartialEq)]
enum Marks {
    Kept,
    Failed,
}

/// What becomes of a log that is to be kept.
enum Saves {
    Kept,
    Failed,
    /// It is not known yet: the log that was handed over last.
    Waiting(Option<Box<ReviewLog>>),
}

/// When the clones answer what they read.
enum Clones {
    AtOnce,
    /// Once they are [let go](Desk::let_go): what they read until then.
    HeldBack(Vec<Input>),
}

impl Desk {
    /// Somebody looks at the change, which is at [`HEAD`].
    fn new() -> Self {
        Self::keeping(Ok(None))
    }

    fn keeping(store: Result<Option<ReviewLog>, ReviewLogNotLoaded>) -> Self {
        let scene = Scene::new();
        let mut desk = Self {
            review: Review::new(Scene::config()),
            change: scene.change(&scene.widgets(), "one"),
            files: BTreeMap::new(),
            store,
            loads: 0,
            reads: Vec::new(),
            answers: Vec::new(),
            asked: 0,
            clones: Clones::AtOnce,
            saves: Saves::Kept,
            minute: 1,
            noted: Vec::new(),
            told: Vec::new(),
            answered: Vec::new(),
            steps: Vec::new(),
            diffs: Diffs::Kept,
            marks: Marks::Kept,
            marked: None,
            kept_marks: None,
        };
        desk.has(BASE, OLD);
        desk.has(HEAD, NEW);
        desk.delivered(HEAD);
        desk.follow(1);
        desk.fetched(HEAD);
        desk
    }

    fn has(&mut self, head: &str, text: &str) {
        let at = (commit(head), "a.rs".to_owned());
        self.files.insert(at, FileAtHead::Text(text.to_owned()));
    }

    fn delivered(&mut self, head: &str) {
        let scene = Scene::new();
        let mut pull_request = scene.pull_request(&scene.widgets(), 7, "one", "main");
        pull_request.head_commit = commit(head);
        let delivery = scene.delivery(vec![pull_request]);
        self.take(Input::Delivered(delivery));
    }

    fn follow(&mut self, followers: u32) {
        self.follow_with(ChangeHead::Pushed, followers);
    }

    fn follow_with(&mut self, unread: ChangeHead, followers: u32) {
        self.take(Input::ChangeFollowersChanged {
            change: self.change.clone(),
            unread,
            followers,
        });
    }

    /// A checkout has the branch at `head`, where the file has `text`.
    fn checkout_at(&mut self, head: &str, text: &str) {
        let scene = Scene::new();
        self.has(head, text);
        let checkout = scene.checkout_at(&scene.widgets(), "one", "main", head, 0);
        self.take(scene.stated(self.minute, vec![checkout]));
    }

    fn fetched_here(&mut self, head: &str) {
        self.fetched_of(ChangeHead::Local, head, PATCH);
    }

    /// The agent commits `text` as `head`, and does not push.
    fn commits(&mut self, head: &str, text: &str) {
        self.checkout_at(head, text);
        self.fetched_here(head);
    }

    /// I look at what is here, and set Delete on the line that was not pushed.
    fn delete_what_is_here(&mut self) -> Thread {
        self.follow_with(ChangeHead::Local, 1);
        self.commits(LOCAL_HEAD, HERE);
        self.delete_line_at(LOCAL_HEAD, 3)
    }

    fn delete_line_at(&mut self, head: &str, start: u32) -> Thread {
        let answer = self.ask(DraftRequest::AddComment {
            path: "a.rs".to_owned(),
            place: line(start),
            head: commit(head),
            says: Says::Stamp(Stamp::from(StampKind::Delete)),
            saw: OnThePlace::Nothing,
        });
        match answer {
            Ok(DraftAnswer::Changed(changed)) => changed.thread,
            other => panic!("a thread, and not {other:?}"),
        }
    }

    fn send_all(&mut self) {
        self.ask(send()).unwrap();
        let sent = self.ask(DraftRequest::EndSending {
            request: RequestId::new("r-00000001").unwrap(),
            how: SendingEnded::Sent { message: None },
        });
        sent.unwrap();
    }

    /// How each thread stands.
    fn stands(&self) -> Vec<Stands> {
        let (log, _) = self.review.changes().review_log(&self.change).unwrap();
        log.threads().map(|it| log.stands(it)).collect()
    }

    fn fetched(&mut self, head: &str) {
        self.fetched_with(head, PATCH);
    }

    fn fetched_with(&mut self, head: &str, patch: &str) {
        self.fetched_of(ChangeHead::Pushed, head, patch);
    }

    fn fetched_of(&mut self, which: ChangeHead, head: &str, patch: &str) {
        let diff = ChangeDiff {
            commits: Vec::new(),
            patch: patch.to_owned(),
        };
        self.take(Input::Fetched {
            change: self.change.clone(),
            which,
            against: BranchName::new("main").unwrap(),
            range: range(head),
            base: BaseRead::Done,
            diff,
            counted: Vec::new(),
        });
    }

    /// The change moves to `head`, which has `text`.
    fn moves_to(&mut self, head: &str, text: &str) {
        self.has(head, text);
        self.delivered(head);
        self.fetched(head);
    }

    /// The change moves to `head`, whose diff is too large to show.
    fn grows_too_large(&mut self, head: &str) {
        self.has(head, MOVED);
        self.delivered(head);
        let too_large = format!("{PATCH}{}", "\n".repeat(ReviewConfig::LARGEST_SHOWN));
        self.fetched_with(head, &too_large);
        let content = self.review.content(&self.change, ChangeHead::Pushed);
        let files = content.map(|it| it.files);
        assert_eq!(files, Some(ChangeFiles::TooLarge { head: commit(head) }));
    }

    fn hold_reads(&mut self) {
        self.clones = Clones::HeldBack(Vec::new());
    }

    /// The clones answer all that they held back.
    fn let_go(&mut self) {
        if let Clones::HeldBack(read) = std::mem::replace(&mut self.clones, Clones::AtOnce) {
            for read in read {
                self.take(read);
            }
        }
    }

    fn take(&mut self, input: Input) {
        let mut inputs = vec![input];
        let mut steps = 0;
        while let Some(input) = inputs.pop() {
            steps += 1;
            assert!(steps < 100, "each answer leads to the next question");
            for output in self.review.handle(input, Scene::new().at(self.minute)) {
                inputs.extend(self.carry_out(output));
            }
        }
    }

    fn carry_out(&mut self, output: Output) -> Option<Input> {
        match output {
            Output::LoadReviewLog { change } => {
                self.loads += 1;
                let log = self.store.clone().map(|log| log.map(Box::new));
                Some(Input::ReviewLogLoaded { change, log })
            }
            Output::RemoveChangeMarks(_) => {
                self.marked = None;
                self.kept_marks = None;
                None
            }
            Output::ReadDiff { change, range, .. } => {
                self.steps.push(Step::ReadDiff);
                let diff = match self.diffs {
                    Diffs::NotRead => Err(ReadError::Failed),
                    Diffs::TooLarge => Ok(PatchUpTo::TooLarge),
                    Diffs::Kept | Diffs::NotKept | Diffs::Waiting => {
                        Ok(PatchUpTo::Whole(PATCH.to_owned()))
                    }
                };
                Some(Input::DiffRead {
                    change,
                    range,
                    diff,
                })
            }
            Output::SaveDiff { change, diff } => {
                let state = diff.state().clone();
                self.steps.push(Step::KeepDiff(state.clone()));
                let saved = match self.diffs {
                    Diffs::Kept => Ok(()),
                    Diffs::NotKept => Err(DiffNotSaved),
                    Diffs::NotRead | Diffs::TooLarge | Diffs::Waiting => return None,
                };
                Some(Input::DiffSaved {
                    change,
                    state,
                    saved,
                })
            }
            Output::SaveChangeMarks(marks) => {
                self.steps.push(Step::KeepMarks);
                self.marked = Some(marks.clone());
                if self.marks == Marks::Kept {
                    self.kept_marks = Some(marks);
                }
                None
            }
            Output::Emit(ReviewEvent::ChangeReviewed { verdict, .. }) => {
                self.steps.push(Step::Say(verdict));
                None
            }
            Output::SaveReviewLog(log) => {
                self.steps.push(Step::KeepLog(log.reviews().count()));
                let saved = match &mut self.saves {
                    Saves::Kept => {
                        self.store = Ok(Some(*log));
                        Ok(())
                    }
                    Saves::Failed => Err(ReviewLogNotSaved),
                    Saves::Waiting(waiting) => {
                        *waiting = Some(log);
                        return None;
                    }
                };
                let change = self.change.clone();
                Some(Input::ReviewLogSaved { change, saved })
            }
            Output::Emit(ReviewEvent::ThreadsAnswered { change, answered }) => {
                assert_eq!(self.review.changes().answered(&change), answered);
                self.answered.push(answered);
                None
            }
            noted @ (Output::NoteReviewLogGone(_) | Output::EmptyReviewLog(_)) => {
                if let (Output::EmptyReviewLog(_), Ok(kept)) = (&noted, &mut self.store) {
                    *kept = kept.take().map(ReviewLog::emptied);
                }
                self.noted.push(noted);
                None
            }
            Output::ReadFiles {
                change,
                range,
                files,
            } => {
                self.reads.extend(files.iter().cloned());
                let read = |file: FileOf| {
                    let (commit, path) = match &file {
                        FileOf::Base { path } => (&range.base, path),
                        FileOf::Head { path } => (&range.head, path),
                    };
                    let text = self.files.get(&(commit.clone(), path.clone()));
                    let text = text.cloned().map(Some).ok_or(ReadError::Failed);
                    (file, text)
                };
                let files = files.into_iter().map(read).collect();
                let read = Input::FilesRead {
                    change,
                    range,
                    files,
                };
                match &mut self.clones {
                    Clones::AtOnce => Some(read),
                    Clones::HeldBack(held) => {
                        held.push(read);
                        None
                    }
                }
            }
            Output::AnswerDraft { id, answer } => {
                assert!(id <= Ticket::new(self.asked));
                self.steps.push(Step::Answer);
                self.answers.push(answer);
                None
            }
            Output::PublishChange {
                unread,
                update: ChangeUpdate::Threads(threads),
                ..
            } => {
                let content = self.review.content(&self.change, unread);
                assert_eq!(content.map(|it| it.threads), Some(threads.clone()));
                if let ChangeThreads::Ready(threads) = threads {
                    let told = threads.iter();
                    let told = told
                        .map(|it| (it.thread.comment.id.0, it.sits.as_ref().map(|it| it.placed)));
                    self.told.push(told.collect());
                }
                None
            }
            _ => None,
        }
    }

    fn ask(&mut self, request: DraftRequest) -> Answer {
        self.begin(request);
        self.answers.pop().expect("an answer")
    }

    /// Asks for what may be answered later.
    fn begin(&mut self, request: DraftRequest) {
        self.asked += 1;
        self.take(Input::DraftAsked {
            id: Ticket::new(self.asked),
            change: self.change.clone(),
            request,
        });
    }

    /// What `comment` says, or anything when it is not there.
    fn says(&self, comment: CommentId) -> Says {
        let log = self.review.changes().review_log(&self.change);
        let thread = log.and_then(|(log, _)| log.thread_of(comment));
        let reply = thread.and_then(|it| it.replies.iter().find(|it| it.id == comment));
        match (reply, thread) {
            (Some(reply), _) => Says::Words(reply.words.clone()),
            (None, Some(thread)) => thread.comment.says.clone(),
            (None, None) => Says::Stamp(StampKind::Keep.into()),
        }
    }

    fn take_off(&self, comment: CommentId) -> DraftRequest {
        let saw = self.says(comment);
        DraftRequest::DeleteComment { comment, saw }
    }

    fn add(&mut self, place: Sided<Span>, kind: StampKind) -> Thread {
        match self.ask(add(place, kind)) {
            Ok(DraftAnswer::Changed(changed)) => changed.thread,
            other => panic!("a thread, and not {other:?}"),
        }
    }

    /// Where each thread sits now.
    fn placed(&self) -> Vec<Placed> {
        let (log, places) = self.review.changes().review_log(&self.change).unwrap();
        log.threads().map(|it| places[&it.id].placed).collect()
    }

    fn numbers(&self) -> Vec<u32> {
        let (log, _) = self.review.changes().review_log(&self.change).unwrap();
        log.threads().map(|it| it.comment.id.0).collect()
    }
}

#[test]
fn a_comment_is_on_the_text_of_its_file_and_is_kept() {
    let mut desk = Desk::new();
    assert_eq!(desk.loads, 1);
    assert_eq!(desk.reads, []);

    let thread = desk.add(line(2), StampKind::Bad);
    assert_eq!(thread.written_on, range(HEAD));
    let path = "a.rs".to_owned();
    assert_eq!(desk.reads, [FileOf::Head { path }]);
    let kept = desk.store.clone().unwrap().unwrap();
    assert_eq!(kept.threads().collect::<Vec<_>>(), [&thread]);
}

#[test]
fn an_old_line_is_read_at_the_base() {
    let mut desk = Desk::new();
    let Sided::New(span) = line(2) else {
        unreachable!("a new line")
    };

    let thread = desk.add(Sided::Old(span), StampKind::Delete);
    assert_eq!(thread.anchor.place(), Sided::Old(span));
    let stamp = thread.comment.says.stamp().unwrap();
    assert_eq!(stamp.kind, StampKind::PutBack);
}

#[test]
fn a_comment_needs_a_change_and_a_file_that_are_there_and_the_head_that_i_saw() {
    let mut desk = Desk::new();
    let not_there = desk.ask(add(line(9), StampKind::Bad));
    assert!(matches!(not_there, Err(DraftError::NoPlace { .. })));
    let mut other = add(line(1), StampKind::Bad);
    if let DraftRequest::AddComment { path, .. } = &mut other {
        "b.rs".clone_into(path);
    }
    let path = "b.rs".to_owned();
    assert_eq!(desk.ask(other), Err(DraftError::NoSuchFile { path }));

    desk.moves_to(NEXT_HEAD, NEW);
    let error = DraftError::AnotherHead {
        head: commit(HEAD),
        now: commit(NEXT_HEAD),
    };
    assert_eq!(desk.ask(add(line(1), StampKind::Bad)), Err(error));

    let scene = Scene::new();
    desk.change = scene.change(&scene.gadgets(), "two");
    let change = desk.change.clone();
    let unknown = desk.ask(add(line(1), StampKind::Bad));
    assert_eq!(unknown, Err(DraftError::UnknownChange { change }));
}

#[test]
fn a_file_that_cannot_be_read_as_text_takes_no_comment() {
    let mut desk = Desk::new();
    let at = (commit(HEAD), "a.rs".to_owned());
    desk.files.insert(at, FileAtHead::Binary { bytes: 9 });

    let path = "a.rs".to_owned();
    let answer = desk.ask(add(line(1), StampKind::Bad));
    assert_eq!(answer, Err(DraftError::FileNotRead { path }));
}

#[test]
fn a_new_head_places_the_threads_again_and_resolves_what_is_done() {
    let mut desk = Desk::new();
    desk.add(line(4), StampKind::Bad);
    desk.add(line(2), StampKind::Delete);
    let Ok(DraftAnswer::Taken { sending, .. }) = desk.ask(send()) else {
        panic!("it is on its way");
    };
    let first = sending.text.lines().next().unwrap();
    assert_eq!(first, "2 stamps on widgets#7, at 1111111.");
    let ended = desk.ask(DraftRequest::EndSending {
        request: sending.request,
        how: SendingEnded::Sent { message: None },
    });
    assert!(matches!(ended, Ok(DraftAnswer::Ended(threads)) if threads.len() == 2));

    desk.moves_to(NEXT_HEAD, "one();\nother();\ntwo();\nthree();\n");
    assert_eq!(desk.placed(), [Placed::At(line(4)), Placed::Outdated]);
    let far = "3333333333333333333333333333333333333333";
    desk.moves_to(far, "one();\ntwo();\nthree();\n");
    assert_eq!(desk.placed(), [Placed::At(line(3)), Placed::Gone]);
    let kept = desk.store.clone().unwrap().unwrap();
    let resolved: Vec<bool> = kept.threads().map(|it| it.resolved.is_some()).collect();
    assert_eq!(resolved, [false, true]);
}

#[test]
fn without_an_address_i_only_hear_what_is_on_its_way() {
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    let ask = DraftRequest::TakeCommentsToSend {
        request: RequestId::new("r-00000002").unwrap(),
        to: None,
    };
    let error = TakeError::NothingToSend;
    assert_eq!(desk.ask(ask.clone()), Err(DraftError::NotTaken { error }));

    let taken = desk.ask(send()).unwrap();
    assert_eq!(desk.ask(ask), Ok(taken), "as it was taken, and for whom");
}

#[test]
fn a_file_that_cannot_be_read_decides_nothing_until_it_is() {
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    desk.delivered(NEXT_HEAD);
    desk.fetched(NEXT_HEAD);
    // Where it is now is not known, and it stays.
    let (log, places) = desk.review.changes().review_log(&desk.change).unwrap();
    let comment = log.threads().next().unwrap().comment.id;
    assert!(places.is_empty());
    let reads = desk.reads.len();
    desk.delivered(NEXT_HEAD);
    assert_eq!(desk.reads.len(), reads);
    let error = TakeError::NotPlaced { comment };
    assert_eq!(desk.ask(send()), Err(DraftError::NotTaken { error }));
    assert_eq!(desk.numbers(), [1]);

    desk.has(NEXT_HEAD, "zero();\none();\nnew();\ntwo();\n");
    desk.follow(0);
    desk.follow(1);
    assert_eq!(desk.placed(), [Placed::At(line(3))]);
}

#[test]
fn once_the_diff_is_too_large_what_i_wrote_goes_with_the_code_that_it_was_written_on() {
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    let why = desk.add(line(1), StampKind::Why).comment.id;
    let keep = desk.add(line(4), StampKind::Keep).comment.id;
    desk.grows_too_large(NEXT_HEAD);
    desk.review = Review::new(Scene::config());
    desk.told.clear();
    desk.delivered(NEXT_HEAD);
    desk.follow(1);
    desk.grows_too_large(NEXT_HEAD);
    let there = desk.told.last().expect("they are said after a restart");
    assert_eq!(there[..], [(1, None), (2, None), (3, None)]);

    let off = desk.take_off(keep);
    assert!(matches!(desk.ask(off), Ok(DraftAnswer::Deleted(_))));
    let changed = desk.ask(DraftRequest::ChangeComment {
        comment: why,
        saw: desk.says(why),
        says: Says::Words(Words::new("who calls it?", Given::Typed).unwrap()),
    });
    assert!(matches!(changed, Ok(DraftAnswer::Changed(_))));

    let Ok(DraftAnswer::Taken { sending, left }) = desk.ask(send()) else {
        panic!("it is on its way");
    };
    assert_eq!((sending.comments.len(), left), (2, 0));
    let text = sending.text.as_str();
    assert!(
        text.starts_with("2 comments on widgets#7, at 2222222.\n"),
        "{text}"
    );
    let bad = "1. BAD  a.rs, line 2\n    \
               The diff of this change is too large to say where this is now. \
               The lines and the code are those of 1111111, where I wrote this.\n    \
               | new();\n";
    assert!(text.contains(bad), "{text}");
    assert!(text.contains("I wrote: who calls it?"), "{text}");
    desk.ask(DraftRequest::EndSending {
        request: sending.request,
        how: SendingEnded::Sent { message: None },
    })
    .unwrap();
    assert_eq!(desk.stands(), [Stands::Sent, Stands::Sent]);
}

#[test]
fn a_stamp_on_the_code_from_before_the_diff_grew_too_large_is_refused_for_its_head() {
    let mut desk = Desk::new();
    desk.grows_too_large(NEXT_HEAD);

    let error = DraftError::AnotherHead {
        head: commit(HEAD),
        now: commit(NEXT_HEAD),
    };
    assert_eq!(desk.ask(add_at(HEAD, 1)), Err(error));
    // Nothing can be put on the head of now: review holds none of its files.
    let change = desk.change.clone();
    let on_now = desk.ask(add_at(NEXT_HEAD, 1));
    assert_eq!(on_now, Err(DraftError::NoFiles { change }));
}

#[test]
fn what_was_kept_is_there_again_and_its_numbers_go_on() {
    let mut desk = Desk::new();
    let first = desk.add(line(2), StampKind::Bad);
    let mut desk = Desk::keeping(desk.store);

    assert_eq!(desk.placed(), [Placed::At(line(2))]);
    let second = desk.add(line(1), StampKind::Why);
    assert_eq!(second.comment.id.0, first.comment.id.0 + 1);
}

#[test]
fn nothing_is_written_over_a_log_that_could_not_be_loaded() {
    let mut desk = Desk::keeping(Err(ReviewLogNotLoaded));
    let change = desk.change.clone();
    let answer = desk.ask(add(line(1), StampKind::Bad));
    assert_eq!(answer, Err(DraftError::NotLoaded { change }));
    assert_eq!(desk.store, Err(ReviewLogNotLoaded));

    // It is asked for again the next time.
    desk.store = Ok(None);
    desk.add(line(1), StampKind::Bad);
}

#[test]
fn a_comment_that_went_comes_back_on_its_place() {
    let mut desk = Desk::new();
    let thread = desk.add(line(2), StampKind::Bad);
    let comment = thread.comment.id;
    let gone = desk.ask(desk.take_off(comment));
    assert_eq!(gone, Ok(DraftAnswer::Deleted(Box::new(thread.clone()))));

    desk.moves_to(NEXT_HEAD, "zero();\none();\nnew();\ntwo();\n");
    let thread = Box::new(thread);
    let back = desk.ask(DraftRequest::RestoreComment {
        thread,
        saw: OnThePlace::Nothing,
    });
    assert!(matches!(back, Ok(DraftAnswer::Changed(_))));
    assert_eq!(desk.placed(), [Placed::At(line(3))]);
}

#[test]
fn a_stamp_right_after_a_push_or_a_restart_leaves_the_one_that_was_on_its_line() {
    let mut stayed = Desk::new();
    stayed.add(line(2), StampKind::Bad);
    let mut restarted = Desk::keeping(stayed.store.clone());
    for desk in [&mut stayed, &mut restarted] {
        desk.hold_reads();
        desk.moves_to(NEXT_HEAD, MOVED);
        desk.begin(add_at(NEXT_HEAD, 2));
        assert_eq!(desk.answers, []);

        desk.let_go();
        let answer = desk.answers.pop();
        assert!(matches!(
            answer,
            Some(Ok(DraftAnswer::Changed(changed))) if changed.before.is_none()
        ));
        assert_eq!(desk.placed(), [Placed::At(line(3)), Placed::At(line(2))]);
    }
}

#[test]
fn while_a_push_is_fetched_a_stamp_on_the_head_before_is_refused_and_one_on_the_new_head_waits() {
    let mut desk = Desk::new();
    desk.has(NEXT_HEAD, MOVED);
    desk.delivered(NEXT_HEAD);

    desk.begin(add_at(NEXT_HEAD, 2));
    assert_eq!(desk.answers, []);
    desk.fetched(NEXT_HEAD);
    assert!(matches!(
        desk.answers.pop(),
        Some(Ok(DraftAnswer::Changed(_)))
    ));

    let far = "3333333333333333333333333333333333333333";
    desk.delivered(far);
    desk.begin(add_at(NEXT_HEAD, 2));
    let error = DraftError::AnotherHead {
        head: commit(NEXT_HEAD),
        now: commit(far),
    };
    assert_eq!(desk.answers, [Err(error)]);
}

#[test]
fn a_file_that_is_read_for_an_older_head_places_nothing() {
    let mut desk = Desk::new();
    let thread = desk.add(line(2), StampKind::Bad);
    let comment = thread.comment.id;
    desk.ask(desk.take_off(comment)).unwrap();
    desk.hold_reads();
    desk.begin(add_at(HEAD, 1));
    desk.begin(DraftRequest::RestoreComment {
        thread: Box::new(thread),
        saw: OnThePlace::Nothing,
    });
    desk.moves_to(NEXT_HEAD, MOVED);
    let error = DraftError::AnotherHead {
        head: commit(HEAD),
        now: commit(NEXT_HEAD),
    };
    assert_eq!(desk.answers, [Err(error)]);

    desk.let_go();
    assert!(matches!(
        desk.answers.pop(),
        Some(Ok(DraftAnswer::Changed(_)))
    ));
    assert_eq!(desk.placed(), [Placed::At(line(3))]);
}

#[test]
fn what_is_taken_right_after_a_push_has_the_lines_of_its_head_and_nothing_that_is_done() {
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Delete);
    desk.add(line(4), StampKind::Bad);
    desk.hold_reads();
    desk.moves_to(NEXT_HEAD, "one();\ntwo();\nthree();\n");
    desk.begin(send());
    assert_eq!(desk.answers, []);

    desk.let_go();
    let Some(Ok(DraftAnswer::Taken { sending, .. })) = desk.answers.pop() else {
        panic!("it is on its way");
    };
    assert!(
        sending
            .text
            .starts_with("1 stamp on widgets#7, at 2222222.")
    );
    assert!(sending.text.contains("a.rs, line 3\n"), "{}", sending.text);
}

#[test]
fn nothing_is_taken_of_a_change_whose_files_are_not_there() {
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    let mut restarted = Desk::keeping(desk.store);
    restarted.review = Review::new(Scene::config());
    restarted.delivered(NEXT_HEAD);

    let change = restarted.change.clone();
    assert_eq!(restarted.ask(send()), Err(DraftError::NoFiles { change }));
    assert_eq!(restarted.numbers(), [1]);
}

#[test]
fn a_delete_is_done_when_its_whole_file_goes_also_when_no_file_is_read_for_it() {
    let deleted = "\
diff --git a/a.rs b/a.rs
deleted file mode 100644
--- a/a.rs
+++ /dev/null
@@ -1,3 +0,0 @@
-one();
-old();
-two();
";
    let added = "diff --git a/b.rs b/b.rs\nnew file mode 100644\n";
    for (patch, stays) in [
        (deleted.to_owned(), vec![]),
        (format!("{deleted}{added}"), vec![1]),
    ] {
        let mut desk = Desk::new();
        desk.add(line(2), StampKind::Delete);
        let reads = desk.reads.len();
        desk.delivered(NEXT_HEAD);
        desk.fetched_with(NEXT_HEAD, &patch);

        assert_eq!(desk.numbers(), stays);
        assert_eq!(desk.reads.len(), reads);
    }
}

#[test]
fn what_is_on_its_way_is_taken_again_without_files_and_once_the_pull_request_is_closed() {
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    let taken = desk.ask(send()).unwrap();
    let mut desk = Desk::keeping(desk.store);
    desk.review = Review::new(Scene::config());
    assert_eq!(desk.ask(send()), Ok(taken.clone()));

    desk.delivered(HEAD);
    desk.take(Input::Delivered(Scene::new().delivery(Vec::new())));
    assert_eq!(desk.ask(send()), Ok(taken));
    let ended = desk.ask(DraftRequest::EndSending {
        request: RequestId::new("r-00000001").unwrap(),
        how: SendingEnded::Sent { message: None },
    });
    assert!(matches!(ended, Ok(DraftAnswer::Ended(threads)) if threads.len() == 1));
}

#[test]
fn nothing_is_said_to_be_there_before_it_is_kept() {
    let mut desk = Desk::new();
    desk.saves = Saves::Waiting(None);
    desk.begin(add(line(2), StampKind::Bad));
    desk.begin(send());
    assert_eq!(desk.answers, []);
    assert_eq!(desk.numbers(), []);

    let kept = |desk: &mut Desk| {
        let change = desk.change.clone();
        desk.take(Input::ReviewLogSaved {
            change,
            saved: Ok(()),
        });
    };
    kept(&mut desk);
    assert_eq!(desk.answers.len(), 1);
    assert_eq!(desk.numbers(), [1]);
    let Saves::Waiting(Some(log)) = &desk.saves else {
        panic!("what is taken is to be kept");
    };
    assert!(log.sending().is_some());
    kept(&mut desk);
    assert!(matches!(desk.answers[1], Ok(DraftAnswer::Taken { .. })));
}

#[test]
fn what_could_not_be_kept_was_not_done() {
    let mut desk = Desk::new();
    let comment = desk.add(line(2), StampKind::Bad).comment.id;
    desk.saves = Saves::Failed;
    let change = desk.change.clone();
    let not_saved = Err(DraftError::NotSaved { change });
    assert_eq!(desk.ask(add(line(4), StampKind::Why)), not_saved);
    let mut other = add(line(2), StampKind::Why);
    if let DraftRequest::AddComment { saw, .. } = &mut other {
        let says = desk.says(comment);
        *saw = OnThePlace::Comment { comment, says };
    }
    assert_eq!(desk.ask(other), not_saved);
    let delete = desk.take_off(comment);
    assert_eq!(desk.ask(delete.clone()), not_saved);
    assert_eq!(desk.ask(send()), not_saved);
    assert_eq!(desk.numbers(), [1]);
    assert_eq!(desk.placed(), [Placed::At(line(2))]);

    // Nothing was taken, so it can go.
    desk.saves = Saves::Kept;
    assert!(matches!(desk.ask(delete), Ok(DraftAnswer::Deleted(_))));
}

#[test]
fn what_resolved_by_itself_and_could_not_be_kept_is_not_tried_over_and_over() {
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Delete);
    desk.saves = Saves::Failed;
    desk.moves_to(NEXT_HEAD, "one();\ntwo();\nthree();\n");
    assert_eq!(desk.numbers(), []);

    desk.saves = Saves::Kept;
    let head = commit(NEXT_HEAD);
    let mut other = add(line(1), StampKind::Bad);
    if let DraftRequest::AddComment { head: at, .. } = &mut other {
        *at = head;
    }
    desk.ask(other).unwrap();
    let kept = desk.store.clone().unwrap().unwrap();
    assert_eq!(kept.threads().count(), 1);
}

#[test]
fn a_log_goes_once_its_change_is_gone_for_long_and_not_when_its_marks_do() {
    let scene = Scene::new();
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    desk.take(Input::Requested {
        id: Ticket::new(99),
        request: Request::MarkUnread {
            from: None,
            change: desk.change.clone(),
        },
    });
    assert_eq!(desk.noted, []);

    let gone = |desk: &mut Desk, minute: i64| {
        desk.minute = minute;
        desk.take(Input::Delivered(scene.delivery(Vec::new())));
        desk.take(scene.stated(minute, Vec::new()));
    };
    let noted = |since: Option<i64>| {
        Output::NoteReviewLogGone(KeptReviewLog {
            change: scene.change(&scene.widgets(), "one"),
            gone_since: since.map(|minute| scene.at(minute)),
        })
    };
    gone(&mut desk, 2);
    assert_eq!(desk.noted, [noted(Some(2))]);
    desk.delivered(HEAD);
    assert_eq!(desk.noted[1..], [noted(None)]);
    gone(&mut desk, 3);

    // After a restart it goes by what was kept, and nobody has to look at the change.
    let mut desk = Desk::keeping(desk.store);
    desk.review = Review::new(Scene::config());
    let change = desk.change.clone();
    desk.take(listed(KeptReviewLog {
        change: change.clone(),
        gone_since: Some(scene.at(3)),
    }));
    let kept_for = chrono::TimeDelta::days(ReviewConfig::KEEP_MARKS_DAYS).num_minutes();
    gone(&mut desk, 2 + kept_for);
    assert_eq!(desk.noted, []);
    gone(&mut desk, 3 + kept_for);
    assert_eq!(desk.noted, [Output::EmptyReviewLog(change)]);
}

#[test]
fn a_log_whose_time_is_over_stays_until_every_source_looked_everywhere() {
    let scene = Scene::new();
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    let change = desk.change.clone();
    let late = chrono::TimeDelta::days(ReviewConfig::KEEP_MARKS_DAYS).num_minutes() + 10;
    let restarted = |desk: Desk| {
        let mut desk = Desk::keeping(desk.store);
        desk.review = Review::new(Scene::config());
        desk.minute = late;
        desk.take(listed(KeptReviewLog {
            change: scene.change(&scene.widgets(), "one"),
            gone_since: Some(scene.at(1)),
        }));
        assert_eq!(desk.noted, []);
        desk
    };
    let looked = |looked| {
        let mut input = scene.stated(late, Vec::new());
        if let Input::BranchesStated { stated, .. } = &mut input {
            stated.looked = looked;
        }
        input
    };

    // The branch is found with the rest, and nobody had to ask the forge.
    let mut desk = restarted(desk);
    desk.take(looked(Looked::NotEverywhere));
    desk.take(looked(Looked::WhereItCould));
    assert_eq!(desk.noted, []);
    let branch = scene.checkout(&scene.widgets(), "one");
    desk.take(scene.stated(late, vec![branch]));
    let back = KeptReviewLog {
        change: change.clone(),
        gone_since: None,
    };
    assert_eq!(desk.noted, [Output::NoteReviewLogGone(back)]);

    // Nothing has the branch, and the forge has not said whether its pull request is open.
    let mut desk = restarted(desk);
    desk.take(scene.stated(late, Vec::new()));
    assert_eq!(desk.noted, []);
    desk.take(Input::Delivered(scene.delivery(Vec::new())));
    assert_eq!(desk.noted, [Output::EmptyReviewLog(change)]);
}

#[test]
fn a_log_whose_time_is_over_stays_until_the_forge_answered_after_it() {
    let scene = Scene::new();
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    desk.take(scene.stated(desk.minute, Vec::new()));
    desk.take(Input::Delivered(scene.delivery(Vec::new())));
    desk.noted.clear();
    desk.minute += chrono::TimeDelta::days(ReviewConfig::KEEP_MARKS_DAYS).num_minutes();

    // Its pull request is open again, and nobody asked the forge since.
    desk.take(scene.stated(desk.minute, Vec::new()));
    assert_eq!(desk.noted, []);
    desk.delivered(HEAD);

    let back = KeptReviewLog {
        change: desk.change.clone(),
        gone_since: None,
    };
    assert_eq!(desk.noted, [Output::NoteReviewLogGone(back)]);
}

#[test]
fn a_thread_that_asks_again_for_a_later_comment_does_not_come_back() {
    let mut desk = Desk::new();
    let comment = desk.add(line(2), StampKind::Bad).comment.id;
    let Ok(DraftAnswer::Deleted(mut thread)) = desk.ask(desk.take_off(comment)) else {
        panic!("a comment that was not sent goes");
    };
    thread.again = Some(comment);
    let refused = desk.ask(DraftRequest::RestoreComment {
        thread,
        saw: OnThePlace::Nothing,
    });
    let error = CommentError::NeverWent { comment };
    assert_eq!(refused, Err(DraftError::Comment { error }));
}

#[test]
fn whoever_follows_hears_where_my_threads_are_also_when_only_the_place_is_another_one() {
    let mut desk = Desk::new();
    assert_eq!(desk.told, [vec![]]);
    desk.told.clear();
    desk.add(line(2), StampKind::Bad);
    assert_eq!(desk.told, [vec![(1, Some(Placed::At(line(2))))]]);
    let kept = desk.store.clone();
    desk.told.clear();

    desk.hold_reads();
    desk.moves_to(NEXT_HEAD, MOVED);
    // Its place in the files of before is no place in these.
    assert_eq!(desk.told, [vec![(1, None)]]);
    desk.let_go();
    assert_eq!(desk.told[1..], [vec![(1, Some(Placed::At(line(3))))]]);
    assert_eq!(desk.store, kept);
}

#[test]
fn nobody_hears_of_what_is_being_saved_or_was_not_kept() {
    let mut desk = Desk::new();
    let comment = desk.add(line(2), StampKind::Bad).comment.id;
    desk.told.clear();

    desk.saves = Saves::Waiting(None);
    desk.begin(desk.take_off(comment));
    let content = desk.review.content(&desk.change, ChangeHead::Pushed);
    let Some(ChangeThreads::Ready(threads)) = content.map(|it| it.threads) else {
        panic!("the log is there");
    };
    assert_eq!(threads.len(), 1);
    assert!(threads[0].sits.is_some());

    let change = desk.change.clone();
    let saved = Err(ReviewLogNotSaved);
    desk.take(Input::ReviewLogSaved { change, saved });
    assert_eq!(desk.told, Vec::<Vec<_>>::new());
    assert_eq!(desk.placed(), [Placed::At(line(2))]);
}

#[test]
fn a_change_that_nobody_knows_and_nothing_is_kept_of_leaves_no_log() {
    let mut desk = Desk::new();
    let scene = Scene::new();
    desk.change = scene.change(&scene.widgets(), "never-was");
    let change = desk.change.clone();
    let end = DraftRequest::EndSending {
        request: RequestId::new("r-00000001").unwrap(),
        how: SendingEnded::Refused,
    };
    let resolve = DraftRequest::ResolveThread {
        thread: NamedThread::Thread(ThreadId(1)),
        by: Caller::Me,
    };
    let reply = DraftRequest::Reply {
        thread: NamedThread::Thread(ThreadId(1)),
        by: Caller::Me,
        words: Words::new("Well?", Given::Typed).unwrap(),
    };
    for request in [end, resolve, reply, send()] {
        let unknown = DraftError::UnknownChange {
            change: change.clone(),
        };
        assert_eq!(desk.ask(request), Err(unknown));
        assert_eq!(desk.review.changes().review_log(&change), None);
    }
}

#[test]
fn places_that_were_forgotten_while_a_save_failed_do_not_come_back() {
    let mut desk = Desk::new();
    let comment = desk.add(line(2), StampKind::Bad).comment.id;
    desk.saves = Saves::Waiting(None);
    desk.begin(desk.take_off(comment));
    // A read for another head comes late, and then the next head is on its way.
    desk.take(Input::FilesRead {
        change: desk.change.clone(),
        range: range(NEXT_HEAD),
        files: BTreeMap::new(),
    });
    desk.delivered(NEXT_HEAD);
    let change = desk.change.clone();
    let saved = Err(ReviewLogNotSaved);
    desk.take(Input::ReviewLogSaved { change, saved });
    let changes = desk.review.changes();
    let (_, places) = changes.review_log(&desk.change).unwrap();
    assert_eq!(places.len(), 0);
}

#[test]
fn a_change_that_is_gone_while_its_files_are_there_is_asked_for_once() {
    let scene = Scene::new();
    let gone = |desk: &mut Desk| {
        desk.take(scene.stated(desk.minute, Vec::new()));
        desk.take(Input::Delivered(scene.delivery(Vec::new())));
    };

    // It goes while its head is on its way, and nothing was written on it.
    let mut desk = Desk::new();
    desk.review = Review::new(Scene::config());
    desk.loads = 0;
    desk.delivered(HEAD);
    desk.follow(1);
    gone(&mut desk);
    desk.fetched(HEAD);
    assert!(desk.loads <= 1, "{}", desk.loads);

    // What was kept of it runs out.
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    gone(&mut desk);
    let loads = desk.loads;
    desk.store = Ok(None);
    let kept_for = chrono::TimeDelta::days(ReviewConfig::KEEP_MARKS_DAYS).num_minutes();
    desk.minute += kept_for;
    gone(&mut desk);
    let removed = Output::EmptyReviewLog(desk.change.clone());
    assert_eq!(desk.noted.last(), Some(&removed));
    desk.fetched(HEAD);
    assert_eq!(desk.loads, loads);
}

#[test]
fn a_thread_has_its_place_in_the_files_of_the_one_who_began_to_follow_last_and_none_in_the_other_head()
 {
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Why);
    desk.checkout_at(LOCAL_HEAD, MOVED);
    let first_line = |desk: &Desk, unread| {
        let content = desk.review.content(&desk.change, unread);
        let Some(ChangeThreads::Ready(threads)) = content.map(|it| it.threads) else {
            panic!("the threads are read");
        };
        let sits = threads[0].sits.as_ref().map(|sits| sits.placed);
        sits.map(|placed| match placed {
            Placed::At(Sided::New(span)) => span.lines.start,
            other => panic!("on a new line, and not {other:?}"),
        })
    };

    desk.follow_with(ChangeHead::Local, 1);
    desk.fetched_here(LOCAL_HEAD);

    assert_eq!(first_line(&desk, ChangeHead::Local), Some(3));
    assert_eq!(first_line(&desk, ChangeHead::Pushed), None);
    let on_the_other = desk.ask(add_at(HEAD, 1));
    let error = DraftError::OtherHead {
        head: commit(HEAD),
        now: commit(LOCAL_HEAD),
    };
    assert_eq!(on_the_other, Err(error));

    desk.follow_with(ChangeHead::Local, 0);

    assert_eq!(first_line(&desk, ChangeHead::Pushed), Some(2));
}

/// Whether a comment is still mine alone, or an agent has it.
#[derive(Debug, Clone, Copy)]
enum Went {
    NotYet,
    ToAnAgent,
}

impl Went {
    const BOTH: [Self; 2] = [Self::NotYet, Self::ToAnAgent];

    fn stands(self) -> Stands {
        match self {
            Self::NotYet => Stands::NotSent,
            Self::ToAnAgent => Stands::Sent,
        }
    }

    /// What is left of a Delete whose line went from the head that it was written at.
    fn once_it_is_done(self) -> Vec<Stands> {
        match self {
            Self::NotYet => Vec::new(),
            Self::ToAnAgent => vec![Stands::Resolved],
        }
    }
}

/// A Delete on a line that was not pushed.
fn deleted_here(went: Went) -> Desk {
    let mut desk = Desk::new();
    let thread = desk.delete_what_is_here();
    assert_eq!(thread.of_head, ChangeHead::Local);
    if let Went::ToAnAgent = went {
        desk.send_all();
    }
    assert_eq!(desk.stands(), [went.stands()]);
    desk
}

#[test]
fn a_delete_on_a_line_that_was_not_pushed_stays_while_what_was_pushed_is_shown() {
    for went in Went::BOTH {
        // I count what is pushed again.
        let mut desk = deleted_here(went);
        desk.follow_with(ChangeHead::Local, 0);
        assert_eq!(desk.placed(), [Placed::Gone]);
        assert_eq!(desk.stands(), [went.stands()]);
        desk.follow_with(ChangeHead::Local, 1);
        assert_eq!(desk.placed(), [Placed::At(line(3))]);

        // A second window looks at what is pushed.
        let mut desk = deleted_here(went);
        desk.follow(2);
        assert_eq!(desk.placed(), [Placed::Gone]);
        assert_eq!(desk.stands(), [went.stands()]);

        // Its worktree goes, with a commit that nobody pushed.
        let mut desk = deleted_here(went);
        desk.take(Scene::new().stated(desk.minute, Vec::new()));
        assert_eq!(desk.placed(), [Placed::Gone]);
        assert_eq!(desk.stands(), [went.stands()]);
    }
}

#[test]
fn a_delete_stays_when_a_pull_request_appears_at_an_older_commit() {
    for went in Went::BOTH {
        let mut desk = Desk::new();
        desk.commits(LOCAL_HEAD, HERE);
        // The forge knows no pull request of it any more, so who counts what is pushed is shown what is here.
        desk.take(Input::Delivered(Scene::new().delivery(Vec::new())));
        desk.fetched_here(LOCAL_HEAD);
        desk.delete_line_at(LOCAL_HEAD, 3);
        if let Went::ToAnAgent = went {
            desk.send_all();
        }

        desk.moves_to(NEXT_HEAD, NEW);

        assert_eq!(desk.placed(), [Placed::Gone]);
        assert_eq!(desk.stands(), [went.stands()]);
    }
}

#[test]
fn a_delete_of_what_is_here_is_done_once_the_agent_commits_and_also_when_i_only_see_its_push() {
    for went in Went::BOTH {
        let mut desk = deleted_here(went);
        desk.commits(NEXT_LOCAL_HEAD, NEW);
        assert_eq!(desk.stands(), went.once_it_is_done());

        // I look at what is pushed. While the forge is behind, each push says nothing about it.
        let mut desk = deleted_here(went);
        desk.follow_with(ChangeHead::Local, 0);
        desk.checkout_at(NEXT_LOCAL_HEAD, NEW);
        desk.moves_to(NEXT_HEAD, NEW);
        assert_eq!(desk.stands(), [went.stands()]);
        desk.moves_to(NEXT_LOCAL_HEAD, NEW);
        assert_eq!(desk.stands(), went.once_it_is_done());
    }
}

#[test]
fn a_delete_of_what_was_pushed_is_done_once_the_commit_that_i_look_at_here_is_pushed() {
    let mut desk = Desk::new();
    let thread = desk.delete_line_at(HEAD, 2);
    assert_eq!(thread.of_head, ChangeHead::Pushed);
    desk.send_all();
    desk.follow_with(ChangeHead::Local, 1);
    desk.commits(LOCAL_HEAD, "one();\ntwo();\nthree();\n");
    assert_eq!(desk.placed(), [Placed::Gone]);
    assert_eq!(desk.stands(), [Stands::Sent]);

    // The files that I look at stay the same.
    desk.delivered(LOCAL_HEAD);

    assert_eq!(desk.stands(), [Stands::Resolved]);
}

#[test]
fn what_i_write_is_about_the_head_of_whoever_began_to_follow_last_also_when_others_follow_it() {
    let mut desk = Desk::new();
    desk.follow_with(ChangeHead::Local, 1);
    desk.commits(LOCAL_HEAD, HERE);
    let is_about = |desk: &mut Desk, head| desk.ask(add_at(head, 1)).is_ok();
    assert!(is_about(&mut desk, LOCAL_HEAD));

    desk.follow(2);
    assert!(is_about(&mut desk, HEAD));

    // One that goes is no one that began.
    desk.follow_with(ChangeHead::Local, 2);
    desk.follow(1);
    assert!(is_about(&mut desk, LOCAL_HEAD));
}

#[test]
fn an_agent_replies_also_when_the_change_is_gone_by_then() {
    let scene = Scene::new();
    let mut desk = Desk::new();
    let thread = desk.add(line(2), StampKind::Why).id;
    desk.ask(send()).unwrap();
    desk.take(scene.stated(desk.minute, Vec::new()));
    desk.take(Input::Delivered(scene.delivery(Vec::new())));

    let replied = desk.ask(DraftRequest::Reply {
        thread: NamedThread::Thread(thread),
        by: Caller::Session {
            id: "a1b2c3d4".into(),
            address: "claude@komrade/one".parse().ok(),
        },
        words: Words::new("Because it is new.", Given::Typed).unwrap(),
    });

    let Ok(DraftAnswer::Changed(changed)) = replied else {
        panic!("{replied:?}")
    };
    assert_eq!(changed.thread.replies.len(), 1);
}

/// `one` on `place`, in place of what is there.
fn suggest(place: Sided<Span>, one: &str) -> DraftRequest {
    let mut request = add(place, StampKind::Bad);
    if let DraftRequest::AddComment { says, .. } = &mut request {
        *says = suggests(one);
    }
    request
}

fn suggests(one: &str) -> Says {
    Says::Suggests {
        suggestion: Suggestion::new(&[one.to_owned()]).unwrap(),
        words: None,
    }
}

#[test]
fn a_suggestion_is_on_whole_lines_that_the_change_has() {
    let Sided::New(span) = line(2) else {
        unreachable!("a new line")
    };
    let part = Span {
        columns: Some(Columns { first: 1, last: 3 }),
        ..span
    };
    let both = Sided::Both {
        old: span,
        new: span,
    };
    let refused = || {
        let error = CommentError::NoSuggestionThere;
        Err(DraftError::Comment { error })
    };
    let mut desk = Desk::new();
    for place in [Sided::Old(span), both, Sided::New(part)] {
        assert_eq!(desk.ask(suggest(place, "newer();")), refused(), "{place:?}");
    }

    // Nor does a comment on one of those become one.
    let comment = desk.add(Sided::New(part), StampKind::Bad).comment.id;
    let says = suggests("newer();");
    let changed = desk.ask(DraftRequest::ChangeComment {
        comment,
        says,
        saw: desk.says(comment),
    });
    assert_eq!(changed, refused());

    let Ok(DraftAnswer::Changed(added)) = desk.ask(suggest(line(2), "newer();")) else {
        panic!("it is on a whole line")
    };
    assert_eq!(added.thread.comment.says, suggests("newer();"));
}

#[test]
fn a_suggestion_that_was_sent_does_not_resolve_itself() {
    let mut desk = Desk::new();
    desk.ask(suggest(line(2), "newer();")).unwrap();
    desk.ask(send()).unwrap();
    desk.ask(DraftRequest::EndSending {
        request: RequestId::new("r-00000001").unwrap(),
        how: SendingEnded::Sent { message: None },
    })
    .unwrap();

    desk.moves_to(NEXT_HEAD, &NEW.replace("new();", "newer();"));
    let (log, _) = desk.review.changes().review_log(&desk.change).unwrap();
    assert!(log.threads().all(|it| it.resolved.is_none()));
    assert_eq!(log.threads().count(), 1);
}

#[test]
fn no_reply_of_mine_is_stuck_when_the_change_is_gone() {
    let scene = Scene::new();
    let mut desk = Desk::new();
    let thread = NamedThread::Thread(desk.add(line(2), StampKind::Why).id);
    desk.ask(send()).unwrap();
    desk.ask(DraftRequest::EndSending {
        request: RequestId::new("r-00000001").unwrap(),
        how: SendingEnded::Sent { message: None },
    })
    .unwrap();
    let reply = |by| DraftRequest::Reply {
        thread,
        by,
        words: Words::new("And now?", Given::Typed).unwrap(),
    };
    let resolve = || DraftRequest::ResolveThread {
        thread,
        by: Caller::Me,
    };
    let Ok(DraftAnswer::Changed(replied)) = desk.ask(reply(Caller::Me)) else {
        panic!("it was sent")
    };
    let waits = replied.thread.replies[0].id;

    desk.take(scene.stated(desk.minute, Vec::new()));
    desk.take(Input::Delivered(scene.delivery(Vec::new())));

    let unknown = DraftError::UnknownChange {
        change: desk.change.clone(),
    };
    assert_eq!(desk.ask(reply(Caller::Me)), Err(unknown));
    let error = CommentError::ReplyWaits { comment: waits };
    assert_eq!(desk.ask(resolve()), Err(DraftError::Comment { error }));
    desk.ask(desk.take_off(waits)).expect("I take it off");
    desk.ask(resolve()).expect("and then nothing holds it");
}

#[test]
fn how_many_threads_wait_for_me_is_said_when_an_answer_is_kept_and_when_i_reply_or_resolve() {
    let mut desk = Desk::new();
    let thread = |id| NamedThread::Thread(id);
    let (one, two) = (
        desk.add(line(1), StampKind::Why).id,
        desk.add(line(2), StampKind::Why).id,
    );
    desk.ask(send()).unwrap();
    let agent = || Caller::Session {
        id: "a1b2c3d4".into(),
        address: "claude@komrade/one".parse().ok(),
    };
    let reply = |thread, by| DraftRequest::Reply {
        thread,
        by,
        words: Words::new("So.", Given::Typed).unwrap(),
    };
    assert_eq!(desk.answered, []);

    desk.saves = Saves::Failed;
    desk.ask(reply(thread(one), agent())).unwrap_err();
    assert_eq!(desk.answered, [], "it is not kept");
    desk.saves = Saves::Kept;
    for id in [one, two, two] {
        desk.ask(reply(thread(id), agent())).unwrap();
    }
    assert_eq!(
        desk.answered,
        [1, 2],
        "the same words again are nothing new"
    );

    // Another run says it before anybody looks at the change, and by what is held once somebody did.
    let log = desk.store.clone().unwrap().unwrap();
    let mut later = Desk::keeping(Ok(Some(log.clone())));
    later.review = Review::new(Scene::config());
    later.answered.clear();
    later.take(listed_as(&log));
    assert_eq!(later.answered, [2]);

    desk.answered.clear();
    desk.ask(reply(thread(one), Caller::Me)).unwrap();
    desk.ask(DraftRequest::ResolveThread {
        thread: thread(two),
        by: Caller::Me,
    })
    .unwrap();
    assert_eq!(desk.answered, [1, 0]);
    desk.take(listed_as(&log));
    assert_eq!(desk.answered, [1, 0], "what is held is newer");
}

#[test]
fn a_number_is_never_handed_out_again_also_when_the_log_of_its_change_was_emptied() {
    let scene = Scene::new();
    let mut desk = Desk::new();
    let old = desk.add(line(2), StampKind::Why).comment.id;
    desk.ask(send()).unwrap();
    let kept_for = chrono::TimeDelta::days(ReviewConfig::KEEP_MARKS_DAYS).num_minutes();
    for minutes in [0, kept_for] {
        desk.minute += minutes;
        desk.take(scene.stated(desk.minute, Vec::new()));
        desk.take(Input::Delivered(scene.delivery(Vec::new())));
    }
    let emptied = Output::EmptyReviewLog(desk.change.clone());
    assert_eq!(desk.noted.last(), Some(&emptied));
    let by_an_old_message = || DraftRequest::ResolveThread {
        thread: NamedThread::OfComment(old),
        by: Caller::Session {
            id: "a1b2c3d4".into(),
            address: "claude@komrade/one".parse().ok(),
        },
    };
    let error = CommentError::CommentGone { comment: old };
    let gone = Err(DraftError::Comment { error });
    assert_eq!(desk.ask(by_an_old_message()), gone);

    // The branch is there again.
    desk.delivered(HEAD);
    desk.fetched(HEAD);
    let new = desk.add(line(2), StampKind::Why).comment.id;
    assert!(new > old, "{new:?}");
    assert_eq!(desk.ask(by_an_old_message()), gone);
}

#[test]
fn a_list_of_the_logs_that_failed_is_asked_for_again_once_the_store_answers_or_i_refresh() {
    let refresh = |desk: &mut Desk| {
        desk.review.handle(
            Input::Requested {
                id: Ticket::new(99),
                request: Request::Refresh { repository: None },
            },
            Scene::new().at(5),
        )
    };
    let lists = |outputs: &[Output]| outputs.contains(&Output::ListReviewLogs);
    let mut desk = Desk::new();
    assert!(!lists(&refresh(&mut desk)), "nothing failed");

    desk.take(Input::ReviewLogsNotListed);
    assert!(lists(&refresh(&mut desk)));
    assert!(!lists(&refresh(&mut desk)), "once");

    desk.take(Input::ReviewLogsNotListed);
    let change = desk.change.clone();
    let saved = Input::ReviewLogSaved {
        change,
        saved: Ok(()),
    };
    assert!(lists(&desk.review.handle(saved, Scene::new().at(5))));
}

/// The state of the diff that the change has.
fn state() -> DiffState {
    KeptDiff::new(vec![PATCH.to_owned()]).state().clone()
}

impl Desk {
    fn finished(&mut self, request: DraftRequest) -> FinishedReview {
        self.steps.clear();
        match self.ask(request) {
            Ok(DraftAnswer::Finished(review)) => *review,
            other => panic!("a finished review, and not {other:?}"),
        }
    }

    fn seen(&self) -> Option<CommitRange> {
        self.marked.as_ref()?.seen().cloned()
    }

    fn kept_log(&self) -> ReviewLog {
        self.store.clone().unwrap().unwrap()
    }

    /// The number of the review whose seen mark is kept.
    fn applied(&self) -> Option<ReviewId> {
        self.kept_marks.as_ref()?.reviewed()
    }

    /// Does `request` with the seen mark.
    fn by_hand(&mut self, request: Request) {
        let id = Ticket::new(900);
        self.take(Input::Requested { id, request });
    }

    /// The next run, which starts from the log and the marks that this one kept.
    fn restarted(self) -> Self {
        let log = self.kept_log();
        let mut next = Self::keeping(self.store);
        next.review = Review::new(Scene::config());
        next.steps.clear();
        next.marked.clone_from(&self.kept_marks);
        next.kept_marks.clone_from(&self.kept_marks);
        next.take(Input::ChangeMarksLoaded(LoadedChangeMarks {
            marks: self.kept_marks.into_iter().collect(),
            not_read: Vec::new(),
        }));
        next.take(listed_as(&log));
        next
    }
}

#[test]
fn a_review_is_finished_once_its_diff_and_its_log_are_kept_and_then_i_have_seen_it() {
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    let review = desk.finished(finish(Verdict::RequestChanges, Some("Not yet."), HEAD));

    let steps = [
        Step::KeepDiff(state()),
        Step::KeepLog(1),
        Step::KeepMarks,
        Step::Say(Verdict::RequestChanges),
        Step::Answer,
    ];
    assert_eq!(desk.steps, steps);
    assert_eq!(review.on, range(HEAD));
    assert_eq!(review.diff, ReviewedDiff::Kept(state()));
    assert_eq!(review.comments, [CommentId(1)].into());
    assert_eq!(desk.seen(), Some(range(HEAD)));
    let log = desk.kept_log();
    assert_eq!(log.last_review(), Some(&review));
    assert_eq!(desk.applied(), Some(ReviewId(1)));

    // The same commits again, and the stamp goes to the agent all the same.
    desk.finished(finish(Verdict::Approve, None, HEAD));
    assert_eq!(desk.applied(), Some(ReviewId(2)));
    assert!(matches!(desk.ask(send()), Ok(DraftAnswer::Taken { .. })));
}

#[test]
fn a_review_is_made_on_the_head_that_i_saw_also_when_the_change_moved_on() {
    let mut desk = Desk::new();
    desk.moves_to(NEXT_HEAD, MOVED);
    let review = desk.finished(finish(Verdict::Approve, None, HEAD));

    assert_eq!(desk.steps[..2], [Step::ReadDiff, Step::KeepDiff(state())]);
    assert_eq!(review.on, range(HEAD));
    assert_eq!(desk.seen(), Some(range(HEAD)));
}

#[test]
fn nothing_is_finished_when_the_diff_cannot_be_read_or_kept_or_the_log_cannot() {
    let mut desk = Desk::new();
    desk.add(line(2), StampKind::Bad);
    let before = desk.kept_log();
    let approve = || finish(Verdict::Approve, None, HEAD);

    desk.diffs = Diffs::NotKept;
    assert_eq!(desk.ask(approve()), Err(DraftError::DiffNotSaved));
    desk.diffs = Diffs::NotRead;
    let refused = desk.ask(finish(Verdict::Approve, None, NEXT_HEAD));
    assert!(matches!(refused, Err(DraftError::DiffNotRead { .. })));
    desk.diffs = Diffs::Kept;
    desk.saves = Saves::Failed;
    assert!(matches!(
        desk.ask(approve()),
        Err(DraftError::NotSaved { .. })
    ));
    assert_eq!(desk.kept_log(), before);
    assert_eq!(desk.seen(), None);
    assert!(!desk.steps.iter().any(|it| matches!(it, Step::Say(_))));

    desk.saves = Saves::Kept;
    assert_eq!(desk.finished(approve()).id, ReviewId(1));
}

#[test]
fn only_an_approval_is_finished_without_a_word() {
    let mut desk = Desk::new();
    for verdict in [Verdict::Comment, Verdict::RequestChanges] {
        let error = FinishError::SaysNothing;
        let refused = desk.ask(finish(verdict, None, HEAD));
        assert_eq!(refused, Err(DraftError::NotFinished { error }));
    }
    assert_eq!(desk.steps, [Step::Answer, Step::Answer], "no diff is kept");
    desk.finished(finish(Verdict::Comment, Some("Nice."), HEAD));
    desk.finished(finish(Verdict::Approve, None, HEAD));
}

#[test]
fn a_diff_over_the_limit_is_not_kept_and_the_review_says_so() {
    let mut desk = Desk::new();
    let finished = |desk: &mut Desk, most| {
        desk.review = Review::new(Scene::config().with_diffs_up_to(most));
        desk.delivered(HEAD);
        desk.follow(1);
        desk.fetched(HEAD);
        desk.finished(finish(Verdict::Approve, None, HEAD))
    };
    let bytes = PATCH.len();

    let most_bytes = bytes - 1;
    let review = finished(&mut desk, most_bytes);
    assert_eq!(review.diff, ReviewedDiff::TooLarge { most_bytes });
    assert!(!desk.steps.contains(&Step::KeepDiff(state())));
    assert_eq!(desk.seen(), Some(range(HEAD)));
    let review = finished(&mut desk, bytes);
    assert_eq!(review.diff, ReviewedDiff::Kept(state()));

    // The clones stopped reading one that review does not hold.
    desk.diffs = Diffs::TooLarge;
    let review = desk.finished(finish(Verdict::Approve, None, NEXT_HEAD));
    let most_bytes = bytes;
    assert_eq!(review.diff, ReviewedDiff::TooLarge { most_bytes });
}

#[test]
fn the_same_request_finishes_one_review_however_often_it_is_asked() {
    let mut desk = Desk::new();
    desk.saves = Saves::Waiting(None);
    let request = finish(Verdict::Approve, None, HEAD);
    // A double click: the second one comes while the first one is being kept.
    desk.begin(request.clone());
    desk.begin(request.clone());
    let change = desk.change.clone();
    desk.saves = Saves::Kept;
    desk.take(Input::ReviewLogSaved {
        change,
        saved: Ok(()),
    });
    let [first, second] = &desk.answers[..] else {
        panic!("two answers, and not {:?}", desk.answers)
    };
    assert_eq!(first, second);
    assert!(matches!(first, Ok(DraftAnswer::Finished(it)) if it.id == ReviewId(1)));

    // And a retry, though the diff could not be read now.
    desk.diffs = Diffs::NotKept;
    let again = desk.finished(request.clone());
    assert_eq!(
        (again.id, &desk.steps[..]),
        (ReviewId(1), &[Step::Answer][..])
    );

    // It is no other review.
    let DraftRequest::Finish { request: id, .. } = &request else {
        unreachable!("it finishes one")
    };
    let mut other = finish(Verdict::Comment, Some("Hm."), HEAD);
    if let DraftRequest::Finish { request, .. } = &mut other {
        *request = id.clone();
    }
    let error = FinishError::RequestUsed {
        request: id.clone(),
    };
    assert_eq!(desk.ask(other), Err(DraftError::NotFinished { error }));
}

#[test]
fn a_retry_after_a_restart_is_answered_before_the_change_is_known_and_a_new_review_is_not() {
    let mut desk = Desk::new();
    let request = finish(Verdict::Approve, None, HEAD);
    desk.finished(request.clone());
    let mut next = desk.restarted();
    assert_eq!(next.finished(request).id, ReviewId(1));
    assert_eq!(next.steps, [Step::Answer]);
    let new = next.ask(finish(Verdict::Approve, None, HEAD));
    assert!(
        matches!(new, Err(DraftError::UnknownChange { .. })),
        "{new:?}"
    );
}

#[test]
fn what_a_session_says_does_not_wait_for_the_diff_of_a_review() {
    let mut desk = Desk::new();
    let thread = desk.add(line(2), StampKind::Bad);
    desk.ask(send()).unwrap();
    desk.ask(DraftRequest::EndSending {
        request: RequestId::new("r-00000001").unwrap(),
        how: SendingEnded::Sent { message: None },
    })
    .unwrap();
    desk.diffs = Diffs::Waiting;
    desk.begin(finish(Verdict::Approve, None, HEAD));
    // What I do waits for my review, as it is of the next one.
    desk.begin(add(line(3), StampKind::Why));
    let by = Caller::Session {
        id: "s-1".into(),
        address: Some("claude@komrade/one".parse().unwrap()),
    };
    let words = Words::new("Done.", Given::Typed).unwrap();
    let reply = DraftRequest::Reply {
        thread: NamedThread::Thread(thread.id),
        by,
        words,
    };
    let replied = desk.ask(reply.clone());
    assert!(
        matches!(replied, Ok(DraftAnswer::Changed(_))),
        "{replied:?}"
    );
    assert_eq!(desk.answers, []);
    // It may be about what I did with a thread that it has.
    let resolve = DraftRequest::ResolveThread {
        thread: NamedThread::Thread(thread.id),
        by: Caller::Me,
    };
    desk.begin(resolve);
    desk.begin(reply);
    assert_eq!(desk.answers, []);

    let change = desk.change.clone();
    let state = state();
    desk.take(Input::DiffSaved {
        change,
        state,
        saved: Ok(()),
    });
    let [
        Ok(DraftAnswer::Finished(review)),
        Ok(DraftAnswer::Changed(_)),
        Ok(DraftAnswer::Resolved(_)),
        Ok(DraftAnswer::Changed(_)),
    ] = &desk.answers[..]
    else {
        panic!("all in the order of before, and not {:?}", desk.answers)
    };
    assert_eq!(review.comments, [CommentId(1)].into());
}

#[test]
fn the_next_start_sets_the_seen_mark_that_was_not_kept_and_says_nothing_again() {
    let mut desk = Desk::new();
    desk.marks = Marks::Failed;
    for verdict in [Verdict::RequestChanges, Verdict::Approve] {
        desk.finished(finish(verdict, Some("Again."), HEAD));
        assert_eq!(desk.applied(), None);
    }

    let mut desk = desk.restarted();
    assert_eq!(desk.steps, [Step::KeepMarks]);
    assert_eq!(desk.seen(), Some(range(HEAD)));
    assert_eq!(desk.applied(), Some(ReviewId(2)));

    // Once it is kept, one that I take back does not come back.
    desk.delivered(HEAD);
    let change = desk.change.clone();
    desk.by_hand(Request::UnmarkSeen { change });
    assert_eq!(desk.seen(), None);
    let desk = desk.restarted();
    assert_eq!(desk.steps, []);
    assert_eq!((desk.seen(), desk.applied()), (None, Some(ReviewId(2))));
}

#[test]
fn a_log_that_is_read_late_does_not_change_the_seen_mark_that_i_set_or_took_back_since() {
    let mut desk = Desk::new();
    desk.marks = Marks::Failed;
    desk.finished(finish(Verdict::Approve, None, HEAD));
    let store = desk.store;

    for takes_back in [false, true] {
        let mut next = Desk::keeping(Err(ReviewLogNotLoaded));
        next.take(Input::ChangeMarksLoaded(LoadedChangeMarks::default()));
        let change = next.change.clone();
        let seen = range(HEAD);
        next.by_hand(Request::MarkSeen {
            change: change.clone(),
            seen,
        });
        if takes_back {
            next.by_hand(Request::UnmarkSeen { change });
        } else {
            next.moves_to(NEXT_HEAD, MOVED);
            let seen = range(NEXT_HEAD);
            next.by_hand(Request::MarkSeen { change, seen });
        }
        let mine = next.seen();
        next.store.clone_from(&store);
        next.follow(0);
        next.follow(1);
        assert_eq!(next.applied(), Some(ReviewId(1)));
        assert_eq!(next.seen(), mine);
    }
}

#[test]
fn my_last_verdict_is_known_from_the_start_and_goes_with_the_change() {
    let at = |desk: &Desk| {
        let changes = desk.review.changes();
        let now = changes.verdict(&desk.change, ChangeHead::Pushed);
        now.map(|it| (it.last.verdict, it.since))
    };
    let mut desk = Desk::new();
    assert_eq!(at(&desk), None);
    desk.finished(finish(Verdict::Comment, Some("Hm."), HEAD));
    desk.finished(finish(Verdict::Approve, None, HEAD));
    let approved = Some((Verdict::Approve, SinceVerdict::Nothing));
    assert_eq!(at(&desk), approved);
    let content = desk.review.content(&desk.change, ChangeHead::Pushed);
    let told = content.and_then(|it| it.last_verdict);
    assert_eq!(told.map(|it| it.last.verdict), Some(Verdict::Approve));

    let mut next = desk.restarted();
    next.delivered(HEAD);
    assert_eq!(at(&next), approved, "and nobody looked at the change");

    let scene = Scene::new();
    let kept_for = chrono::TimeDelta::days(ReviewConfig::KEEP_MARKS_DAYS).num_minutes();
    for minutes in [0, kept_for] {
        next.minute += minutes;
        next.take(scene.stated(next.minute, Vec::new()));
        next.take(Input::Delivered(scene.delivery(Vec::new())));
    }
    next.delivered(HEAD);
    assert_eq!(at(&next), None);
    assert_eq!(next.review.changes().reviewed_at(&next.change), None);
}

#[test]
fn a_review_is_read_as_text_also_when_its_files_are_not_there_and_nothing_is_kept_for_that() {
    let mut desk = Desk::new();
    let read = |review: Option<u32>| DraftRequest::ReadAsText {
        review: review.map(ReviewId),
    };
    assert_eq!(desk.ask(read(None)), Err(DraftError::NothingWritten));
    desk.add(line(2), StampKind::Bad);
    desk.finished(finish(Verdict::Comment, None, HEAD));
    let mut next = desk.restarted();
    next.steps.clear();
    let Ok(DraftAnswer::AsText(text)) = next.ask(read(Some(1))) else {
        panic!("a text");
    };
    assert!(text.as_str().contains("1. BAD"), "{}", text.as_str());
    let review = ReviewId(2);
    let none = Err(DraftError::NoSuchReview { review });
    assert_eq!(next.ask(read(Some(2))), none);
    assert_eq!(next.steps, [Step::Answer, Step::Answer]);
}

#[test]
fn a_seen_mark_is_not_set_over_marks_that_cannot_be_read() {
    let mut desk = Desk::new();
    desk.marks = Marks::Failed;
    desk.finished(finish(Verdict::Approve, None, HEAD));
    let log = desk.kept_log();

    let mut next = Desk::keeping(desk.store);
    next.review = Review::new(Scene::config());
    next.steps.clear();
    next.take(Input::ChangeMarksNotLoaded);
    next.take(listed_as(&log));
    assert_eq!(next.steps, []);
}

/// Which of `diffs` review has removed when the store says that it keeps them.
fn removed(review: &mut Review, diffs: &[&DiffState]) -> Vec<DiffState> {
    let diffs = diffs.iter().map(|it| (*it).clone()).collect();
    let outputs = review.handle(Input::DiffsListed { diffs }, Scene::new().at(9));
    let removed = outputs.into_iter().filter_map(|output| match output {
        Output::RemoveDiff(state) => Some(state),
        _ => None,
    });
    removed.collect()
}

#[test]
fn a_diff_that_no_review_names_goes_and_nothing_does_while_a_log_cannot_be_read() {
    let mut desk = Desk::new();
    desk.finished(finish(Verdict::Approve, None, HEAD));
    let log = desk.kept_log();
    let other = KeptDiff::new(vec!["+other\n".to_owned()]).state().clone();
    let named = state();
    let both = [&named, &other];
    let Input::ReviewLogsListed(all) = listed_as(&log) else {
        unreachable!("it lists the logs")
    };
    let after = |listed: Input| {
        let mut review = Review::new(Scene::config());
        let outputs = review.handle(listed, Scene::new().at(1));
        let asks = outputs.contains(&Output::ListDiffs);
        (asks, removed(&mut review, &both))
    };

    assert_eq!(
        after(Input::ReviewLogsListed(all.clone())),
        (true, vec![other.clone()])
    );
    let nameless = ListedReviewLogs {
        nameless: 1,
        ..all.clone()
    };
    assert_eq!(after(Input::ReviewLogsListed(nameless)), (false, vec![]));
    let mut unread = all;
    unread.logs[0].says = None;
    assert_eq!(after(Input::ReviewLogsListed(unread)), (false, vec![]));
    assert_eq!(after(Input::ReviewLogsNotListed), (false, vec![]));
}

#[test]
fn a_diff_that_is_being_kept_for_a_review_is_not_removed() {
    let mut desk = Desk::new();
    let none = || Input::ReviewLogsListed(ListedReviewLogs::default());
    desk.diffs = Diffs::Waiting;
    desk.begin(finish(Verdict::Approve, None, HEAD));
    desk.review.handle(none(), Scene::new().at(1));
    assert_eq!(removed(&mut desk.review, &[&state()]), []);

    // The same while the log is on its way, and when it is kept.
    desk.saves = Saves::Waiting(None);
    let change = desk.change.clone();
    desk.take(Input::DiffSaved {
        change: change.clone(),
        state: state(),
        saved: Ok(()),
    });
    desk.review.handle(none(), Scene::new().at(1));
    assert_eq!(removed(&mut desk.review, &[&state()]), []);
    desk.take(Input::ReviewLogSaved {
        change,
        saved: Ok(()),
    });
    desk.review.handle(none(), Scene::new().at(1));
    assert_eq!(removed(&mut desk.review, &[&state()]), []);
}
