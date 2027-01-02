//! The tasks that do what the state asks of the daemon: they follow the inbox for the head that counts, the sessions,
//! the fleet, my mailbox, how the tabs of the workspaces are laid out, the stream of each change that the window looks at,
//! the files of each worktree that it lists and the [terminals](crate::attached) that it is attached to, send the operations of review, change the layouts, ask the sessions to start, open and end one, and ask the workspaces to
//! adopt a worktree, to add a repository, or to archive or remove a workspace.
//!
//! They run on a Tokio runtime of their own thread, because the control plane's client speaks on Tokio and the
//! window runs on gpui. Two channels join the two: effects go in, and inputs come out, each with its moment.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use exn::{Exn, ResultExt};
use futures::FutureExt;
use futures::channel::mpsc as to_the_window;
use futures::future::BoxFuture;
use komrade_control_api::{Feature, StreamMessage};
use komrade_control_client::{
    ControlClient, ControlClientConfiguration, ControlClientError, LiveStream, SendError,
    StreamError, SubjectStreamError,
};
use komrade_fleet_client::FleetClient;
use komrade_hq_change::{
    ChangeMark, ChangeMessage, FilesMessage, Finish, Mailed, Mailing, MarkWas, NotMarked, NotRead,
    NotWritten, Since, Take, Write, Wrote,
};
use komrade_hq_inbox::{
    AdditionOutcome, AdoptionOutcome, EndOutcome, InboxMessage, WorkspaceEnd, words,
};
use komrade_hq_mail::replies::{Outcome, RepliesInput};
use komrade_hq_mail::{MailInput, NoAnswer, ScopeSaid};
use komrade_hq_questions::{
    AnswerOutcome, CodeSaid, DeletionOutcome, LogSaid, LookedUp, QuestionsInput,
};
use komrade_hq_shell::{
    ChangeRef, EndsWithIt, Failure, LayoutAnswer, LayoutRequest, Refusal, StartAnswer, UnreadCounts,
};
use komrade_journal_client::JournalClient;
use komrade_questions_client::{
    Answer, DeleteQuestionError, LogPage, OneQuestion, QuestionsClient, ReadLogError,
    ReadQuestionError,
};
use komrade_review_client::{
    ChangeName, ChangeStream, CountedInboxStream, FinishReview, MarkMoves, MarkRead, MarkedRead,
    ReadFile, Refresh, ReviewClient, TakeCommentsToSend, Timestamp, Unread,
};
use komrade_sessions_client::{
    EndSession, EndSessionError, OpenTerminal, Running, SessionsClient, TerminalOf, WhatRuns,
};
use komrade_walkie_talkie_client::{
    ListError, MailText, MarkError, MessageReference, MessagesError, Reply, Scope, Send,
    SendError as ReplyError, SendKind, WalkieTalkieClient,
};
use komrade_workspaces_client::{
    AddRepository, AdoptWorktree, AdoptWorktreeError, ArchiveWorkspace, Consent, EndWorkspaceError,
    FilesIn, RemoveWorkspace, UnfinishedEnd, WorkspaceAddress, WorkspacesClient,
    WorktreeFilesStream,
};
use tokio::sync::{OwnedSemaphorePermit, mpsc as from_the_window, watch};
use tokio::task::JoinHandle;

use crate::attached::Attached;
use crate::hq::{Effect, Input};
use crate::starting::{Starting, failure, refused_with};
use crate::unread::nobody_reads;

/// How the app reaches review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowConfiguration {
    /// Required.
    ///
    /// The Unix socket of the daemon whose review the app follows.
    pub socket: PathBuf,
    /// Default: 500 milliseconds.
    ///
    /// How long the app waits before it tries a second time to open the stream. Each later wait is twice as long.
    pub first_wait: Duration,
    /// Default: 5 seconds.
    ///
    /// The longest the app waits between two tries.
    pub longest_wait: Duration,
    /// Default: 30 seconds.
    ///
    /// How long an open stream may bring nothing at all before its daemon counts as one that hangs, and the app opens it
    /// again: twice as long as a daemon waits between two pings.
    pub silence_limit: Duration,
    /// Default: 5.
    ///
    /// How often the app tries again to attach to a terminal of which the daemon says that it cannot be shown for now.
    /// Then it says why, and waits for me.
    pub attach_retries: usize,
    /// Default: 64 MiB.
    ///
    /// The most bytes of one message of a stream. One that says more at once is not opened again by itself: it would say as
    /// much.
    pub largest_message: usize,
}

impl FollowConfiguration {
    /// The defaults, for the daemon that listens on `socket`.
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: socket.into(),
            first_wait: Duration::from_millis(500),
            longest_wait: Duration::from_secs(5),
            silence_limit: Duration::from_secs(30),
            attach_retries: 5,
            largest_message: ControlClientConfiguration::LARGEST_MESSAGE,
        }
    }

    /// How long the app waits between its tries to open a stream, for as long as it takes.
    pub(crate) fn waits(&self) -> ExponentialBuilder {
        ExponentialBuilder::default()
            .with_min_delay(self.first_wait)
            .with_max_delay(self.longest_wait)
            .without_max_times()
    }

    /// For a stream that opens now: over once it may be said to have ended. The window opens it again at once, and one that
    /// ends as soon as it is open is not opened over and over.
    fn rests_after_it_opened(&self) -> tokio::time::Sleep {
        tokio::time::sleep(self.first_wait)
    }

    /// How long the app waits between its tries to attach to a terminal that cannot be shown for now.
    pub(crate) fn waits_to_attach(&self) -> ExponentialBuilder {
        self.waits().with_max_times(self.attach_retries)
    }
}

/// Why the tasks did not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FollowError {
    /// The system gave no thread, no runtime or no client to run them with.
    #[error("the app cannot reach out to a daemon on this system")]
    Unavailable,
}

/// An input for the state.
#[derive(Debug)]
pub struct Arrived {
    pub input: Input,
    /// The moment it arrived.
    pub at: Timestamp,
    /// What a terminal wrote comes in batches, and the next one of that terminal only once this one is dropped: a
    /// session that writes faster than the window draws waits.
    pub batch: Option<Batch>,
}

impl Arrived {
    /// `input`, which arrives now.
    pub(crate) fn now(input: Input) -> Self {
        Self {
            input,
            at: chrono::Utc::now(),
            batch: None,
        }
    }
}

/// Holds back the next batch of a terminal.
#[derive(Debug)]
pub struct Batch {
    pub(crate) _permit: OwnedSemaphorePermit,
}

/// The window's end of the tasks: effects go in. They end when it is let go.
#[derive(Debug, Clone)]
pub struct Effects {
    sender: from_the_window::UnboundedSender<Effect>,
}

impl Effects {
    /// An end with no tasks behind it, and what goes in.
    #[cfg(all(test, target_os = "macos"))]
    pub(crate) fn held() -> (Self, from_the_window::UnboundedReceiver<Effect>) {
        let (sender, effects) = from_the_window::unbounded_channel();
        (Self { sender }, effects)
    }

    /// Hands one effect to the tasks. It never waits.
    pub fn run(&self, effect: Effect) {
        if self.sender.send(effect).is_err() {
            tracing::error!("the tasks that reach review are gone");
        }
    }
}

/// Starts the tasks on a thread of their own, and returns where effects go in and where inputs come out.
///
/// # Errors
///
/// [`FollowError::Unavailable`] when the system gives no thread, no runtime or no client.
pub fn start(
    configuration: FollowConfiguration,
) -> exn::Result<(Effects, to_the_window::UnboundedReceiver<Arrived>), FollowError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .or_raise(|| FollowError::Unavailable)?;
    let (effects, asked) = from_the_window::unbounded_channel();
    let (arrived, inputs) = to_the_window::unbounded();
    let clients = clients(&configuration).or_raise(|| FollowError::Unavailable)?;
    std::thread::Builder::new()
        .name("review".to_owned())
        .spawn(move || runtime.block_on(serve(clients, configuration, asked, arrived)))
        .or_raise(|| FollowError::Unavailable)?;
    Ok((Effects { sender: effects }, inputs))
}

/// How long the daemon may take to adopt a worktree, to make a workspace or to add a repository to one: it searches the
/// directory of a project for a worktree that it does not know, and clones a repository that is not there.
const MAKING_TIMEOUT: Duration = Duration::from_hours(1);

/// The features of the daemon that the app speaks to, on one socket.
struct Clients {
    review: ReviewClient,
    sessions: SessionsClient,
    workspaces: WorkspacesClient,
    mail: WalkieTalkieClient,
    questions: QuestionsClient,
    journal: JournalClient,
    starting: Starting,
}

fn clients(configuration: &FollowConfiguration) -> exn::Result<Clients, ControlClientError> {
    let asks = ControlClientConfiguration {
        silence_limit: Some(configuration.silence_limit),
        largest_message: configuration.largest_message,
        ..ControlClientConfiguration::new(&configuration.socket)
    };
    let patient = ControlClient::new(ControlClientConfiguration {
        request_timeout: MAKING_TIMEOUT,
        ..asks.clone()
    })?;
    let control = ControlClient::new(asks)?;
    let review = ReviewClient::new(control.clone());
    let sessions = SessionsClient::new(control.clone());
    let workspaces = WorkspacesClient::new(patient.clone());
    Ok(Clients {
        mail: WalkieTalkieClient::new(control.clone()),
        questions: QuestionsClient::new(control.clone()),
        journal: JournalClient::new(control.clone()),
        starting: Starting {
            fleet: FleetClient::new(control.clone()),
            sessions: sessions.clone(),
            asking: WorkspacesClient::new(control),
            making: patient,
            review: review.clone(),
            socket: configuration.socket.clone(),
        },
        review,
        sessions,
        workspaces,
    })
}

/// Does every effect that comes in, until the window lets go of its end.
/// The inbox is followed by one stream at a time, and so are the sessions and each change that the window looks at.
async fn serve(
    Clients {
        review,
        sessions,
        workspaces,
        mail,
        questions,
        journal,
        starting,
    }: Clients,
    configuration: FollowConfiguration,
    mut asked: from_the_window::UnboundedReceiver<Effect>,
    arrived: to_the_window::UnboundedSender<Arrived>,
) {
    // Hands on what comes of a question, once it does. A window that is gone needs no input.
    let answer = |coming: BoxFuture<'static, Input>| {
        let arrived = arrived.clone();
        tokio::spawn(async move {
            let input = coming.await;
            let _ = arrived.unbounded_send(Arrived::now(input));
        })
    };
    let mut proposing: Option<JoinHandle<()>> = None;
    let mut following: Option<JoinHandle<()>> = None;
    let mut following_sessions: Option<JoinHandle<()>> = None;
    let mut following_fleet: Option<JoinHandle<()>> = None;
    let mut following_mail: Option<JoinHandle<()>> = None;
    let mut following_questions: Option<JoinHandle<()>> = None;
    let mut following_journal: Option<JoinHandle<()>> = None;
    let mut following_layouts: Option<JoinHandle<()>> = None;
    let mut looking: HashMap<Looked, JoinHandle<()>> = HashMap::new();
    let mut listing: HashMap<String, JoinHandle<()>> = HashMap::new();
    let requests = requests();
    // Told each time that the stream of my mailbox opens.
    let my_mail_opens = watch::Sender::new(());
    let mut listening: BTreeMap<Scope, JoinHandle<()>> = BTreeMap::new();
    let mut attached = Attached::new(sessions.clone(), configuration.clone(), arrived.clone());
    while let Some(effect) = asked.recv().await {
        match effect {
            Effect::LookAt { changes, unread } => {
                let looked: HashSet<Looked> = changes
                    .into_iter()
                    .map(|change| Looked { change, unread })
                    .collect();
                // Letting go of a stream ends it: that is how review learns that the window looks elsewhere.
                looking.retain(|change, stream| {
                    let stays = looked.contains(change) && !stream.is_finished();
                    if !stays {
                        stream.abort();
                    }
                    stays
                });
                for change in looked {
                    looking.entry(change).or_insert_with_key(|change| {
                        tokio::spawn(follow_change(
                            review.clone(),
                            configuration.clone(),
                            change.clone(),
                            arrived.clone(),
                        ))
                    });
                }
            }
            Effect::FollowFiles { worktrees } => {
                listing.retain(|worktree, stream| {
                    let stays = worktrees.contains(worktree) && !stream.is_finished();
                    if !stays {
                        stream.abort();
                    }
                    stays
                });
                for worktree in worktrees {
                    listing.entry(worktree).or_insert_with_key(|worktree| {
                        tokio::spawn(follow_files(
                            starting.asking.clone(),
                            configuration.clone(),
                            worktree.clone(),
                            arrived.clone(),
                        ))
                    });
                }
            }
            Effect::Follow { unread } => {
                if let Some(stream) = following.take() {
                    stream.abort();
                }
                following = Some(tokio::spawn(follow(
                    review.clone(),
                    configuration.clone(),
                    unread,
                    arrived.clone(),
                )));
            }
            Effect::FollowSessions => {
                if let Some(stream) = following_sessions.take() {
                    stream.abort();
                }
                let sessions = sessions.clone();
                following_sessions = Some(tokio::spawn(follow_state(
                    move || {
                        let sessions = sessions.clone();
                        async move { sessions.follow().await }
                    },
                    Says {
                        message: Input::Sessions,
                        refused: |error| Input::SessionsRefused(state_refusal(error)),
                        ended: Input::SessionsEnded,
                    },
                    configuration.clone(),
                    arrived.clone(),
                )));
            }
            Effect::FollowFleet => {
                if let Some(stream) = following_fleet.take() {
                    stream.abort();
                }
                let fleet = starting.fleet.clone();
                following_fleet = Some(tokio::spawn(follow_state(
                    move || {
                        let fleet = fleet.clone();
                        async move { Ok(fleet.follow().await?) }
                    },
                    Says {
                        message: Input::Fleet,
                        refused: |error| Input::FleetRefused(state_refusal(error)),
                        ended: Input::FleetEnded,
                    },
                    configuration.clone(),
                    arrived.clone(),
                )));
            }
            Effect::FollowMessages { scopes } => {
                listening.retain(|scope, stream| {
                    let stays = scopes.contains(scope);
                    if !stays {
                        stream.abort();
                    }
                    stays
                });
                for scope in scopes {
                    listening.entry(scope).or_insert_with_key(|scope| {
                        tokio::spawn(follow_messages(
                            mail.clone(),
                            configuration.clone(),
                            scope.clone(),
                            my_mail_opens.subscribe(),
                            arrived.clone(),
                        ))
                    });
                }
            }
            // Nothing stops these two: the mail asks nothing more of a safehouse until each is answered.
            Effect::AskMessages {
                question,
                safehouse,
                list,
            } => {
                let (mail, arrived) = (mail.clone(), arrived.clone());
                tokio::spawn(async move {
                    let answer = match mail.messages(&list).await {
                        Ok(answer) => answer.map_err(|error| not_listed(&error)),
                        Err(unsent) => Err(unsent_to_the_mail(&unsent)),
                    };
                    // A window that is gone needs no input.
                    let _ = arrived.unbounded_send(Arrived::now(Input::Messages(
                        MailInput::Messages {
                            question,
                            safehouse,
                            answer,
                        },
                    )));
                });
            }
            Effect::AskSafehouse { safehouse, list } => {
                let (mail, arrived) = (mail.clone(), arrived.clone());
                tokio::spawn(async move {
                    let answer = match mail.safehouses(&list).await {
                        Ok(answer) => answer.map_err(|error| not_found(&error)),
                        Err(unsent) => Err(unsent_to_the_mail(&unsent)),
                    };
                    // A window that is gone needs no input.
                    let _ =
                        arrived.unbounded_send(Arrived::now(Input::Messages(MailInput::Found {
                            safehouse,
                            answer,
                        })));
                });
            }
            Effect::MarkMail {
                question,
                safehouse,
                mark,
            } => {
                let (mail, arrived) = (mail.clone(), arrived.clone());
                tokio::spawn(async move {
                    let answer = match mail.mark(&mark).await {
                        Ok(answer) => answer.map_err(|error| not_marked(&error)),
                        Err(unsent) => Err(unsent_to_the_mail(&unsent)),
                    };
                    // A window that is gone needs no input.
                    let _ =
                        arrived.unbounded_send(Arrived::now(Input::Messages(MailInput::Marked {
                            question,
                            safehouse,
                            answer,
                        })));
                });
            }
            // Nothing stops it: what I sent is closed until it is answered.
            Effect::Reply {
                request,
                message,
                body,
            } => {
                let (mail, arrived) = (mail.clone(), arrived.clone());
                let reply = Reply {
                    request: format!("{requests}-{}", request.as_u64()),
                    message: MessageReference::Id(message),
                    body,
                };
                tokio::spawn(async move {
                    let outcome = match mail.reply(&reply).await {
                        Ok(Ok(sent)) => Outcome::Sent {
                            reaches: sent.reaches,
                        },
                        Ok(Err(error)) => not_replied(&error),
                        Err(unsent) => reply_unsent(&unsent),
                    };
                    let answered = RepliesInput::Answered { request, outcome };
                    // A window that is gone needs no input.
                    let _ = arrived.unbounded_send(Arrived::now(Input::Replies(answered)));
                });
            }
            // Nothing stops it: what I answered is closed until something came of it.
            Effect::Answer {
                question,
                given,
                instead_of,
            } => {
                let (questions, arrived) = (questions.clone(), arrived.clone());
                tokio::spawn(async move {
                    let answer = Answer {
                        id: question.clone(),
                        given: given.clone(),
                        instead_of,
                    };
                    let outcome = match questions.answer(answer).await {
                        Ok(said) => AnswerOutcome::of(&given, &said),
                        Err(unsent) => answer_unsent(&unsent),
                    };
                    let came = QuestionsInput::Came { question, outcome };
                    // A window that is gone needs no input.
                    let _ = arrived.unbounded_send(Arrived::now(Input::Questions(came)));
                });
            }
            Effect::ReadLog(read) => {
                let (questions, arrived) = (questions.clone(), arrived.clone());
                tokio::spawn(async move {
                    let said = log_said(questions.read_log(read.clone()).await);
                    let came = QuestionsInput::LogRead { read, said };
                    // A window that is gone needs no input.
                    let _ = arrived.unbounded_send(Arrived::now(Input::Questions(came)));
                });
            }
            Effect::ReadCode(question) => {
                let (questions, arrived) = (questions.clone(), arrived.clone());
                tokio::spawn(async move {
                    let said = code_said(questions.read_question(question.clone()).await);
                    let came = QuestionsInput::CodeRead { question, said };
                    // As above.
                    let _ = arrived.unbounded_send(Arrived::now(Input::Questions(came)));
                });
            }
            Effect::DeleteQuestion(question) => {
                let (questions, arrived) = (questions.clone(), arrived.clone());
                tokio::spawn(async move {
                    let outcome = deletion_said(questions.delete_question(question.clone()).await);
                    let came = QuestionsInput::CameOfDeleting { question, outcome };
                    // As above.
                    let _ = arrived.unbounded_send(Arrived::now(Input::Questions(came)));
                });
            }
            Effect::LookUp(question) => {
                let (questions, arrived) = (questions.clone(), arrived.clone());
                tokio::spawn(async move {
                    let said = looked_up(questions.read_question(question.clone()).await);
                    let came = QuestionsInput::LookedUp { question, said };
                    // As above.
                    let _ = arrived.unbounded_send(Arrived::now(Input::Questions(came)));
                });
            }
            Effect::FollowQuestions => {
                if let Some(stream) = following_questions.take() {
                    stream.abort();
                }
                let questions = questions.clone();
                following_questions = Some(tokio::spawn(follow_state(
                    move || {
                        let questions = questions.clone();
                        async move { Ok(questions.follow().await?) }
                    },
                    Says {
                        message: Input::QuestionsSaid,
                        refused: |error| Input::QuestionsRefused(refusal_of_what_waits(error)),
                        ended: Input::QuestionsEnded,
                    },
                    configuration.clone(),
                    arrived.clone(),
                )));
            }
            Effect::FollowJournal => {
                if let Some(stream) = following_journal.take() {
                    stream.abort();
                }
                let journal = journal.clone();
                following_journal = Some(tokio::spawn(follow_state(
                    move || {
                        let journal = journal.clone();
                        async move { Ok(journal.follow().await?) }
                    },
                    Says {
                        message: Input::Journal,
                        refused: |error| Input::JournalRefused(refusal_of_what_waits(error)),
                        ended: Input::JournalEnded,
                    },
                    configuration.clone(),
                    arrived.clone(),
                )));
            }
            Effect::LetGoOfTheJournal => {
                if let Some(stream) = following_journal.take() {
                    stream.abort();
                }
            }
            Effect::FollowMail => {
                if let Some(stream) = following_mail.take() {
                    stream.abort();
                }
                let (mail, opens) = (mail.clone(), my_mail_opens.clone());
                following_mail = Some(tokio::spawn(follow_state(
                    move || {
                        let (mail, opens) = (mail.clone(), opens.clone());
                        async move {
                            let stream = mail.follow().await?;
                            opens.send_replace(());
                            Ok(stream)
                        }
                    },
                    Says {
                        message: Input::Mail,
                        refused: |error| Input::MailRefused(refusal_of_what_waits(error)),
                        ended: Input::MailEnded,
                    },
                    configuration.clone(),
                    arrived.clone(),
                )));
            }
            Effect::FollowLayouts => {
                if let Some(stream) = following_layouts.take() {
                    stream.abort();
                }
                following_layouts = Some(tokio::spawn(follow_layouts(
                    starting.asking.clone(),
                    configuration.clone(),
                    arrived.clone(),
                )));
            }
            Effect::ChangeLayout(request) => {
                let (workspaces, socket) = (starting.asking.clone(), configuration.socket.clone());
                answer(
                    async move {
                        let workspace = request.workspace().clone();
                        let answered = match request {
                            LayoutRequest::Place(place) => workspaces.place_tab(place).await,
                            LayoutRequest::Close(close) => workspaces.close_tab(close).await,
                            LayoutRequest::Share(share) => workspaces.share_split(share).await,
                        };
                        let answer = match answered {
                            Ok(Ok(laid_out)) => LayoutAnswer::Changed(laid_out),
                            Ok(Err(refused)) => LayoutAnswer::Refused(refused),
                            Err(error) => {
                                LayoutAnswer::Failed(failure(&error, &socket, "lay out the tabs"))
                            }
                        };
                        if !matches!(answer, LayoutAnswer::Changed(_)) {
                            tracing::warn!(%workspace, "laying out the tabs: {answer:?}");
                        }
                        Input::LayoutAnswered { workspace, answer }
                    }
                    .boxed(),
                );
            }
            Effect::MarkRead { change, head } => {
                let review = review.clone();
                tokio::spawn(async move {
                    let mark = MarkRead {
                        repository: change.repository.clone(),
                        branch: change.branch.clone(),
                        head,
                        // Another window may have read more since.
                        moves: MarkMoves::Forward,
                    };
                    match review.mark_read(mark).await {
                        Ok(Ok(_)) => {}
                        Ok(Err(refused)) => {
                            tracing::warn!(%change, "review did not mark a change read: {refused}")
                        }
                        Err(error) => {
                            tracing::warn!(%change, "review was not asked to mark a change read: {error:?}")
                        }
                    }
                });
            }
            Effect::Draft(write) => {
                let (review, mail) = (review.clone(), mail.clone());
                let (requests, socket) = (requests.clone(), configuration.socket.clone());
                answer(
                    async move {
                        let written = drafted(&review, &mail, &requests, write, &socket).await;
                        if let Err(why) = &written {
                            tracing::warn!("review did not write on the code: {why:?}");
                        }
                        Input::Drafted(written)
                    }
                    .boxed(),
                );
            }
            Effect::MarkChange(mark) => {
                let (review, socket) = (review.clone(), configuration.socket.clone());
                answer(
                    async move {
                        let marked = marked(&review, mark, &socket).await;
                        if let Err(why) = &marked {
                            tracing::warn!("review marked nothing: {why:?}");
                        }
                        Input::Marked(marked)
                    }
                    .boxed(),
                );
            }
            Effect::ReadFile { change, head, path } => {
                let (review, socket) = (review.clone(), configuration.socket.clone());
                answer(
                    async move {
                        let read = review.read_file(ReadFile {
                            repository: change.repository.clone(),
                            head: head.clone(),
                            path: path.to_string(),
                        });
                        let read = match read.await {
                            Ok(read) => read.map_err(NotRead::Refused),
                            Err(error) => Err(NotRead::NotAnswered {
                                reason: match &*error {
                                    SendError::Unavailable { .. } => REVIEW_IS_NOT_THERE.to_owned(),
                                    error => not_answered(error, &socket, "read a whole file"),
                                },
                            }),
                        };
                        if let Err(why) = &read {
                            tracing::warn!(%change, "a file was not read whole: {why:?}");
                        }
                        Input::FileRead {
                            change,
                            head,
                            path,
                            read,
                        }
                    }
                    .boxed(),
                );
            }
            Effect::Attach {
                attach,
                session,
                size,
                weight,
                when_down,
            } => attached.attach(attach, session, size, weight, when_down),
            Effect::Resize {
                attach,
                size,
                weight,
            } => attached.resize(attach, size, weight),
            Effect::Write { attach, bytes } => attached.write(attach, bytes),
            Effect::Detach { attach } => attached.detach(attach),
            Effect::Paste => {
                // The window reads the clipboard itself.
                tracing::error!("the tasks that reach review were asked for the clipboard");
            }
            Effect::OpenPage { .. } => {
                // The window opens it itself.
                tracing::error!("the tasks that reach review were asked to open a page");
            }
            Effect::Copy { .. } => {
                // The window puts what I copy on the clipboard itself.
                tracing::error!("the tasks that reach review were handed text to copy");
            }
            Effect::Keep(_) => {
                // The window keeps its settings itself: it hands this task nothing to keep.
                tracing::error!("the tasks that reach review were handed settings to keep");
            }
            Effect::KeepRecentlyOpened(_) => {
                // The window keeps them itself.
                tracing::error!("the tasks that reach review were handed workspaces to keep");
            }
            Effect::KeepInFront(_) => {
                // The window keeps it itself.
                tracing::error!("the tasks that reach review were handed what is in front to keep");
            }
            Effect::ScrollQuestion(_) => {
                // The window scrolls itself.
                tracing::error!("the tasks that reach review were asked to scroll a question");
            }
            Effect::ScrollCode(_) => {
                // The window scrolls itself.
                tracing::error!("the tasks that reach review were asked to scroll code");
            }
            Effect::ScrollBriefing(_) => {
                // The window scrolls itself.
                tracing::error!("the tasks that reach review were asked to scroll the Briefing");
            }
            Effect::ShowSelected => {
                // The window scrolls itself.
                tracing::error!("the tasks that reach review were asked to scroll the inbox");
            }
            Effect::AskPlaces { question, after } => {
                let starting = starting.clone();
                answer(
                    async move {
                        tokio::time::sleep(after).await;
                        let answer = starting.places().await;
                        Input::Places { question, answer }
                    }
                    .boxed(),
                );
            }
            Effect::AskBranches {
                question,
                list,
                after,
            } => {
                let starting = starting.clone();
                answer(
                    async move {
                        tokio::time::sleep(after).await;
                        let answer = starting.branches(list).await;
                        Input::Branches { question, answer }
                    }
                    .boxed(),
                );
            }
            Effect::AskProposals {
                question,
                propose,
                after,
            } => {
                // The dialog waits for the last one alone, and one that was not asked yet is not to reach a forge.
                if let Some(before) = proposing.take() {
                    before.abort();
                }
                let starting = starting.clone();
                proposing = Some(answer(
                    async move {
                        tokio::time::sleep(after).await;
                        let answer = starting.proposals(propose).await;
                        Input::Proposals { question, answer }
                    }
                    .boxed(),
                ));
            }
            Effect::DropProposals => {
                if let Some(dropped) = proposing.take() {
                    dropped.abort();
                }
            }
            Effect::ReadItemText { question, read } => {
                let starting = starting.clone();
                answer(
                    async move {
                        let answer = starting.item_text(read).await;
                        Input::ItemText { question, answer }
                    }
                    .boxed(),
                );
            }
            Effect::StartWorkspace {
                question,
                start,
                session,
            } => {
                let starting = starting.clone();
                answer(
                    async move {
                        let outcome = starting.workspace(*start, session).await;
                        tracing::info!("starting a workspace: {outcome:?}");
                        Input::WorkStarted { question, outcome }
                    }
                    .boxed(),
                );
            }
            Effect::StartSession {
                question,
                workspace,
                directory,
                runs,
            } => {
                let starting = starting.clone();
                answer(
                    async move {
                        let outcome = starting.session(workspace, directory, runs).await;
                        tracing::info!("starting a session: {outcome:?}");
                        Input::WorkStarted { question, outcome }
                    }
                    .boxed(),
                );
            }
            Effect::AdoptWorktree { row, directory } => {
                let workspaces = workspaces.clone();
                let arrived = arrived.clone();
                let socket = configuration.socket.clone();
                tokio::spawn(async move {
                    let adopt = AdoptWorktree {
                        path: directory.into(),
                        name: None,
                    };
                    let outcome = match workspaces.adopt_worktree(adopt).await {
                        Ok(Ok(_)) => AdoptionOutcome::Adopted,
                        Ok(Err(refused)) => adoption_outcome(&refused),
                        Err(error) => match failure(&error, &socket, "adopt a worktree") {
                            Failure::NotDone { reason } => AdoptionOutcome::Refused { reason },
                            Failure::NotKnown { reason } => AdoptionOutcome::NotKnown { reason },
                        },
                    };
                    if outcome != AdoptionOutcome::Adopted {
                        tracing::warn!(%row, "adopting a worktree: {outcome:?}");
                    }
                    // A window that is gone needs no input.
                    let adoption = Input::Adoption { row, outcome };
                    let _ = arrived.unbounded_send(Arrived::now(adoption));
                });
            }
            Effect::AddRepository {
                workspace,
                repository,
            } => {
                let workspaces = workspaces.clone();
                let arrived = arrived.clone();
                let socket = configuration.socket.clone();
                tokio::spawn(async move {
                    let add = AddRepository {
                        workspace: workspace.clone(),
                        repository: repository.clone(),
                    };
                    let outcome = match workspaces.add_repository(add).await {
                        Ok(Ok(_)) => AdditionOutcome::Added,
                        Ok(Err(refused)) => AdditionOutcome::Refused {
                            reason: refused.to_string(),
                        },
                        Err(error) => match failure(&error, &socket, "add a repository") {
                            Failure::NotDone { reason } => AdditionOutcome::Refused { reason },
                            Failure::NotKnown { reason } => AdditionOutcome::NotKnown { reason },
                        },
                    };
                    if outcome != AdditionOutcome::Added {
                        tracing::warn!(%workspace, %repository, "adding a repository: {outcome:?}");
                    }
                    let addition = Input::Addition {
                        workspace,
                        repository,
                        outcome,
                    };
                    // A window that is gone needs no input.
                    let _ = arrived.unbounded_send(Arrived::now(addition));
                });
            }
            Effect::EndWorkspace {
                workspace,
                end,
                consent,
            } => {
                let (workspaces, socket) = (workspaces.clone(), configuration.socket.clone());
                answer(
                    async move {
                        let outcome =
                            end_workspace(&workspaces, &socket, &workspace, end, consent).await;
                        tracing::info!(%workspace, "ending a workspace: {outcome:?}");
                        Input::WorkspaceEnded { workspace, outcome }
                    }
                    .boxed(),
                );
            }
            Effect::OpenSession { session } => {
                let (sessions, socket) = (sessions.clone(), configuration.socket.clone());
                let open = OpenTerminal {
                    of: TerminalOf::Session {
                        id: session.id.clone(),
                    },
                    client: None,
                };
                answer(
                    async move {
                        let answer = match sessions.open_terminal(open).await {
                            Ok(Ok(_)) => Ok(()),
                            Ok(Err(refused)) => Err(refused_with(&refused)),
                            Err(error) => Err(failure(&error, &socket, "open a session")),
                        };
                        if let Err(failure) = &answer {
                            tracing::warn!(session = %session.id, "opening a session: {failure:?}");
                        }
                        Input::TerminalAnswered { session, answer }
                    }
                    .boxed(),
                );
            }
            Effect::StartInTabs(start) => {
                let starting = starting.clone();
                answer(
                    async move {
                        let directory = start.directory.clone().into();
                        let answer = starting.in_place(directory, start.runs).await;
                        if !matches!(answer, StartAnswer::Started(_)) {
                            tracing::warn!(
                                directory = start.directory,
                                runs = ?start.runs,
                                "starting a session: {answer:?}"
                            );
                        }
                        Input::StartAnswered { start, answer }
                    }
                    .boxed(),
                );
            }
            Effect::AskWhatEnds { session } => {
                let sessions = sessions.clone();
                let what = WhatRuns {
                    id: session.id.clone(),
                };
                answer(
                    async move {
                        let ends = match sessions.what_runs(what).await {
                            Ok(Ok(Running::Nothing)) => EndsWithIt::Nothing,
                            Ok(Ok(Running::AProgram)) => EndsWithIt::AProgram,
                            Ok(Err(refused)) => {
                                tracing::warn!(session = %session.id, "what runs in it: {refused}");
                                EndsWithIt::NotKnown
                            }
                            // An older daemon does not know the question.
                            Err(error) => {
                                tracing::warn!(session = %session.id, "what runs in it: {error:?}");
                                EndsWithIt::NotKnown
                            }
                        };
                        Input::Closes { session, ends }
                    }
                    .boxed(),
                );
            }
            Effect::EndSession { session } => {
                let (sessions, socket) = (sessions.clone(), configuration.socket.clone());
                let end = EndSession {
                    id: session.id.clone(),
                    caller: None,
                };
                answer(
                    async move {
                        let answer = match sessions.end_session(end).await {
                            // Whoever ended it before me did what I want.
                            Ok(Ok(_)) | Ok(Err(EndSessionError::UnknownSession)) => Ok(()),
                            Ok(Err(refused)) => Err(refused_with(&refused)),
                            Err(error) => Err(failure(&error, &socket, "end a session")),
                        };
                        if let Err(failure) = &answer {
                            tracing::warn!(session = %session.id, "ending a session: {failure:?}");
                        }
                        Input::EndAnswered { session, answer }
                    }
                    .boxed(),
                );
            }
            Effect::Refresh => {
                let review = review.clone();
                tokio::spawn(async move {
                    match review.refresh(Refresh::default()).await {
                        Ok(Ok(())) => {}
                        Ok(Err(refused)) => tracing::warn!("review did not refresh: {refused}"),
                        Err(error) => tracing::warn!("review was not asked to refresh: {error:?}"),
                    }
                });
            }
        }
    }
    let one_each = [
        following,
        following_sessions,
        following_fleet,
        following_mail,
        following_questions,
        following_journal,
        following_layouts,
    ];
    let one_each = one_each.into_iter().flatten();
    let of_worktrees = listing.into_values();
    for stream in one_each.chain(looking.into_values()).chain(of_worktrees) {
        stream.abort();
    }
}

/// What came of an adoption that the workspaces answered with an error, in their words.
fn adoption_outcome(refused: &AdoptWorktreeError) -> AdoptionOutcome {
    match refused {
        // The worktree is a workspace, and the daemon tries the rest again by itself.
        AdoptWorktreeError::SessionsNotKept { .. } => AdoptionOutcome::AdoptedWithWarning {
            warning: refused.to_string(),
        },
        AdoptWorktreeError::NameTaken { .. } => AdoptionOutcome::NameTaken {
            reason: refused.to_string(),
        },
        refused => AdoptionOutcome::Refused {
            reason: refused.to_string(),
        },
    }
}

/// Asks to end `workspace`, and to lose what `consent` names alone.
async fn end_workspace(
    workspaces: &WorkspacesClient,
    socket: &Path,
    workspace: &WorkspaceAddress,
    end: WorkspaceEnd,
    consent: Consent,
) -> EndOutcome {
    let workspace = workspace.clone();
    let answer = match end {
        WorkspaceEnd::Archive => {
            let archive = ArchiveWorkspace {
                workspace,
                consent,
                caller: None,
            };
            workspaces.archive_workspace(archive).await
        }
        WorkspaceEnd::Remove => {
            let remove = RemoveWorkspace {
                workspace,
                consent,
                caller: None,
            };
            workspaces.remove_workspace(remove).await
        }
    };
    match answer {
        Ok(Ok(ended)) => EndOutcome::Ended {
            left: ended.left,
            nothing_at: ended.nothing_at,
            files_at: ended.files_at,
        },
        Ok(Err(EndWorkspaceError::ConsentNeeded {
            to_give_up,
            unfinished,
            ..
        })) => EndOutcome::Holds {
            to_give_up,
            unfinished: unfinished.map(|end| match end {
                UnfinishedEnd::Archiving => WorkspaceEnd::Archive,
                UnfinishedEnd::Removing => WorkspaceEnd::Remove,
            }),
        },
        Ok(Err(EndWorkspaceError::IsClone { path, .. })) => EndOutcome::Failed(Failure::NotDone {
            reason: words::is_the_clone(&path),
        }),
        Ok(Err(refused)) => EndOutcome::Failed(refused_with(&refused)),
        Err(error) => EndOutcome::Failed(failure(&error, socket, "archive or remove a workspace")),
    }
}

/// Why review answers nothing while the daemon runs.
const REVIEW_IS_NOT_THERE: &str = "the daemon runs, but its review does not. Its log says why.";

/// Has review set or take back `mark`, and says what was there before.
async fn marked(
    review: &ReviewClient,
    mark: ChangeMark,
    socket: &Path,
) -> Result<MarkWas, NotMarked> {
    let answered = match mark {
        ChangeMark::Seen(mark) => {
            let seen = review.mark_seen(mark).await;
            seen.map(|it| it.map(MarkWas::Seen).map_err(NotMarked::NotSeen))
        }
        ChangeMark::NotSeen(mark) => {
            let unmarked = review.unmark_seen(mark).await;
            unmarked.map(|it| it.map(MarkWas::Seen).map_err(NotMarked::NotUnseen))
        }
        ChangeMark::Read(mark) => {
            let read = review.mark_read(mark).await;
            let went = |MarkedRead { was, is }| MarkWas::Read { was, is };
            read.map(|it| it.map(went).map_err(NotMarked::NotRead))
        }
        ChangeMark::NotRead(mark) => {
            let unread = review.mark_unread(mark).await;
            let went = |was| MarkWas::Read { was, is: None };
            unread.map(|it| it.map(went).map_err(NotMarked::NotUnread))
        }
        ChangeMark::Viewed(mark) => {
            let viewed = review.mark_viewed(mark).await;
            viewed.map(|it| it.map(MarkWas::Viewed).map_err(NotMarked::NotViewed))
        }
        ChangeMark::NotViewed(mark) => {
            let unmarked = review.unmark_viewed(mark).await;
            unmarked.map(|it| it.map(MarkWas::Viewed).map_err(NotMarked::NotViewed))
        }
    };
    answered.unwrap_or_else(|error| {
        Err(NotMarked::NotAnswered {
            reason: match &*error {
                SendError::Unavailable { .. } => REVIEW_IS_NOT_THERE.to_owned(),
                error => not_answered(error, socket, "mark the change"),
            },
        })
    })
}

/// Has review do `write` with what I write on the code, or the mail take it to an agent. `requests` starts every request
/// of this window.
async fn drafted(
    review: &ReviewClient,
    mail: &WalkieTalkieClient,
    requests: &str,
    write: Write,
    socket: &Path,
) -> Result<Wrote, NotWritten> {
    let what = match &write {
        Write::Finish(_) => "finish a review",
        Write::Add(_)
        | Write::Change(_)
        | Write::Delete(_)
        | Write::Restore(_)
        | Write::Resolve(_)
        | Write::Reopen(_)
        | Write::Take(_)
        | Write::Mail(_)
        | Write::End(_) => "write on the code",
    };
    let answered = match write {
        Write::Add(add) => {
            let changed = review.add_comment(add).await;
            changed.map(|it| it.map(|it| Wrote::Changed(Box::new(it))))
        }
        Write::Change(change) => {
            let changed = review.change_comment(change).await;
            changed.map(|it| it.map(|it| Wrote::Changed(Box::new(it))))
        }
        Write::Delete(delete) => {
            let deleted = review.delete_comment(delete).await;
            deleted.map(|it| it.map(|it| Wrote::Deleted(Box::new(it))))
        }
        Write::Restore(restore) => {
            let changed = review.restore_comment(restore).await;
            changed.map(|it| it.map(|it| Wrote::Changed(Box::new(it))))
        }
        Write::Resolve(resolve) => {
            let resolved = review.resolve_thread(resolve).await;
            resolved.map(|it| it.map(|it| Wrote::Resolved(Box::new(it))))
        }
        Write::Reopen(reopen) => {
            let changed = review.reopen_thread(reopen).await;
            changed.map(|it| it.map(|it| Wrote::Changed(Box::new(it))))
        }
        Write::Take(Take {
            change,
            request,
            to,
        }) => {
            // The mail has the replies of this window under numbers alone.
            let request = format!("{requests}-s{request}");
            let take = TakeCommentsToSend {
                repository: change.repository,
                branch: change.branch,
                request: request.clone(),
                address: to,
            };
            let taken = review.take_comments_to_send(take).await;
            taken.map(|it| {
                it.map(|sending| Wrote::Taken {
                    since: match sending.request == request {
                        true => Since::Now,
                        false => Since::Before,
                    },
                    sending: Box::new(sending),
                })
            })
        }
        Write::Mail(mailing) => return Ok(Wrote::Mailed(mailed(mail, &mailing).await)),
        Write::End(end) => {
            let ended = review.end_sending(end).await;
            ended.map(|it| it.map(Wrote::Ended))
        }
        Write::Finish(finish) => {
            let Finish {
                change,
                request,
                verdict,
                words,
                head,
                base,
            } = *finish;
            let finish = FinishReview {
                repository: change.repository,
                branch: change.branch,
                request: format!("{requests}-f{request}"),
                verdict,
                words,
                head,
                base,
            };
            let finished = review.finish_review(finish).await;
            finished.map(|it| it.map(|it| Wrote::Finished(Box::new(it))))
        }
    };
    match answered {
        Ok(wrote) => wrote.map_err(NotWritten::Refused),
        Err(error) => Err(NotWritten::NotAnswered {
            reason: match &*error {
                SendError::Unavailable { .. } => REVIEW_IS_NOT_THERE.to_owned(),
                error => not_answered(error, socket, what),
            },
        }),
    }
}

/// Mails what was taken, as a note. The same one again is sent once, so all of it comes from what was taken.
async fn mailed(mail: &WalkieTalkieClient, mailing: &Mailing) -> Mailed {
    let (subject, body) = as_mail(mailing.sending.text.as_str());
    let send = Send {
        request: mailing.sending.request.clone(),
        to: mailing.sending.address.to_string(),
        kind: SendKind::Note,
        subject,
        body,
        near: None,
        r#in: None,
    };
    match mail.send(&send).await {
        Ok(Ok(sent)) => Mailed::Sent {
            message: sent.id,
            nobody_reads: nobody_reads(&sent.reaches),
        },
        Ok(Err(error)) => not_mailed(&error),
        // Also when nobody was reached now: an earlier try may have been.
        Err(unsent) => Mailed::NotKnown {
            reason: unsent.to_string(),
        },
    }
}

/// What `error` of the mail says of a message that was taken.
fn not_mailed(error: &ReplyError) -> Mailed {
    // Nobody else has this request, so what it was used for is this message, cut in another way by another version.
    if let ReplyError::RequestUsed { .. } = error {
        return Mailed::Damaged;
    }
    match not_replied(error) {
        Outcome::Damaged { .. } => Mailed::Damaged,
        Outcome::Refused { reason } => Mailed::Refused { reason },
        Outcome::Sent { .. } | Outcome::NotAsked { .. } | Outcome::NotKnown { .. } => {
            Mailed::NotKnown {
                reason: error.to_string(),
            }
        }
    }
}

/// As many characters of the first line as the subject of a message has room for.
const LONGEST_SUBJECT: usize = 200;

/// `text` as a message: its first line is what that is about.
fn as_mail(text: &str) -> (MailText, MailText) {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    match first.char_indices().nth(LONGEST_SUBJECT) {
        None => (MailText::new(first), MailText::new(rest)),
        Some((end, _)) => (MailText::new(&first[..end]), MailText::new(text)),
    }
}

/// What to do about a daemon that is older than the app.
pub(crate) const START_THE_NEW_DAEMON: &str =
    "After an update, `komrade daemon install` starts the new one.";

/// Why the daemon on `socket` gave no answer of its own when it was asked to do `what`.
pub(crate) fn not_answered(error: &SendError, socket: &Path, what: &str) -> String {
    match error {
        SendError::Unreachable => format!(
            "no daemon answers on {}. `komrade daemon install` runs one as a service.",
            socket.display()
        ),
        SendError::NotServed { .. } => {
            format!("the daemon is older than this app and cannot {what}. {START_THE_NEW_DAEMON}")
        }
        SendError::Unavailable { .. } => {
            "the daemon runs, but its workspaces do not. Its log says why.".to_owned()
        }
        error => error.to_string(),
    }
}

/// A change that the window looks at, with the head that counts as unread.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Looked {
    change: ChangeRef,
    unread: UnreadCounts,
}

/// `said`, by a stream that is followed with `unread`.
fn with(unread: UnreadCounts, said: Input) -> Input {
    let said = Box::new(said);
    Input::With { unread, said }
}

/// The head that counts, as the query of a stream names it.
fn unread(counts: UnreadCounts) -> Unread {
    match counts {
        UnreadCounts::Pushed => Unread::Pushed,
        UnreadCounts::Here => Unread::Local,
    }
}

/// Opens the stream of a change, trying until it brings its first message, and hands on every message until it
/// ends. A daemon that does not know the change, or serves no stream of one, is not asked again here: the window says
/// so, and its shell decides when to ask again.
async fn follow_change(
    review: ReviewClient,
    configuration: FollowConfiguration,
    looked: Looked,
    arrived: to_the_window::UnboundedSender<Arrived>,
) {
    let Looked {
        change,
        unread: counts,
    } = looked;
    let say = |input: Input| {
        // A window that is gone needs no input.
        let _ = arrived.unbounded_send(Arrived::now(with(counts, input)));
    };
    let refused = |error: &SubjectStreamError| Input::ChangeRefused {
        change: change.clone(),
        refusal: change_refusal(error),
    };
    let name = ChangeName {
        repository: change.repository.clone(),
        branch: change.branch.clone(),
        unread: unread(counts),
    };
    let waits = configuration.waits();
    let opened = (|| open_change(&review, &name))
        .retry(waits)
        .when(
            |error: &Exn<SubjectStreamError>| match change_refusal(error) {
                Refusal::Unreachable | Refusal::Closed => true,
                Refusal::NotServed | Refusal::NotKnown | Refusal::TooLarge => false,
            },
        )
        .notify(|error: &Exn<SubjectStreamError>, _| {
            tracing::debug!(%change, "the stream of a change did not open: {error:?}");
            say(refused(error));
        })
        .await;
    let (mut stream, first) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            tracing::info!(%change, "the stream of a change is not followed: {error:?}");
            say(refused(&error));
            return;
        }
    };
    let said = |message: ChangeMessage| Input::Change {
        change: change.clone(),
        message: Box::new(message),
    };
    say(said(first));
    let rested = configuration.rests_after_it_opened();
    loop {
        match stream.next().await {
            Ok(message) => say(said(message)),
            Err(error) => {
                tracing::info!(%change, "the stream of a change ended: {error:?}");
                // A change that left and is asked for its whole state again is no longer known:
                // opening its stream again would end the same way. So would one that said too much at once.
                say(match &*error {
                    SubjectStreamError::NotKnown
                    | SubjectStreamError::NotServed { .. }
                    | SubjectStreamError::TooLarge => refused(&error),
                    _ => {
                        rested.await;
                        Input::ChangeEnded {
                            change: change.clone(),
                        }
                    }
                });
                return;
            }
        }
    }
}

/// The stream of a change that is open, with its first message: a change that review does not know opens, and
/// ends before it says anything.
async fn open_change(
    review: &ReviewClient,
    change: &ChangeName,
) -> exn::Result<(ChangeStream, ChangeMessage), SubjectStreamError> {
    let mut stream = review.follow_change(change).await?;
    let first = stream.next().await?;
    Ok((stream, first))
}

/// Opens the stream of how the tabs of the workspaces are laid out, trying until it brings its first message, and hands
/// on every message until it ends.
async fn follow_layouts(
    workspaces: WorkspacesClient,
    configuration: FollowConfiguration,
    arrived: to_the_window::UnboundedSender<Arrived>,
) {
    let say = |input: Input| {
        // A window that is gone needs no input.
        let _ = arrived.unbounded_send(Arrived::now(input));
    };
    let opened = (|| async {
        let mut stream = workspaces.follow_layouts().await?;
        let first = stream.next().await.map_err(|error| (*error).clone())?;
        Ok((stream, first))
    })
    .retry(configuration.waits())
    .when(|error: &SubjectStreamError| may_open_again(change_refusal(error)))
    .notify(|error: &SubjectStreamError, _| {
        tracing::debug!("the layouts of the workspaces are not served: {error}");
        say(Input::LayoutsRefused(change_refusal(error)));
    })
    .await;
    let (mut stream, first) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            tracing::info!("the layouts of the workspaces are not followed: {error}");
            say(Input::LayoutsRefused(change_refusal(&error)));
            return;
        }
    };
    say(Input::Layouts(first));
    let rested = configuration.rests_after_it_opened();
    loop {
        match stream.next().await {
            Ok(message) => say(Input::Layouts(message)),
            Err(error) => {
                tracing::info!("the stream of the layouts ended: {error:?}");
                let refusal = change_refusal(&error);
                say(match may_open_again(refusal) {
                    true => {
                        rested.await;
                        Input::LayoutsEnded
                    }
                    false => Input::LayoutsRefused(refusal),
                });
                return;
            }
        }
    }
}

/// Follows the files of the worktree at `worktree`, and opens their stream again each time it ends: a daemon that has
/// not searched its projects yet does not know the worktree, and does so later. One that serves no such stream is asked
/// as seldom as the app waits at most: a newer one may take its place. One that says too much at once is not asked again: it
/// would say as much.
async fn follow_files(
    workspaces: WorkspacesClient,
    configuration: FollowConfiguration,
    worktree: String,
    arrived: to_the_window::UnboundedSender<Arrived>,
) {
    let say = |input: Input| {
        // A window that is gone needs no input.
        let _ = arrived.unbounded_send(Arrived::now(input));
    };
    let refused = |error: &SubjectStreamError| Input::FilesRefused {
        worktree: worktree.clone(),
        refusal: change_refusal(error),
    };
    let said = |message: FilesMessage| Input::Files {
        worktree: worktree.clone(),
        message: Box::new(message),
    };
    let files = FilesIn {
        path: PathBuf::from(&worktree),
    };
    loop {
        let opened = (|| open_files(&workspaces, &files))
            .retry(configuration.waits())
            .when(|error: &SubjectStreamError| {
                let refusal = change_refusal(error);
                refusal != Refusal::NotServed && may_open_again(refusal)
            })
            .notify(|error: &SubjectStreamError, _| {
                tracing::debug!(
                    worktree,
                    "the files of a worktree are not followed: {error}"
                );
                say(refused(error));
            })
            .await;
        let (mut stream, first) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                tracing::debug!(worktree, "the files of a worktree are not served: {error}");
                say(refused(&error));
                if !may_open_again(change_refusal(&error)) {
                    return;
                }
                tokio::time::sleep(configuration.longest_wait).await;
                continue;
            }
        };
        say(said(first));
        loop {
            match stream.next().await {
                Ok(message) => say(said(message)),
                Err(error) => {
                    tracing::info!(worktree, "the stream of the files ended: {error:?}");
                    if !may_open_again(change_refusal(&error)) {
                        say(refused(&error));
                        return;
                    }
                    break;
                }
            }
        }
        // One that ends as soon as it is open is not opened over and over.
        tokio::time::sleep(configuration.first_wait).await;
    }
}

/// Follows where the newest message of `scope` is, and opens that stream again each time it ends. One that the daemon
/// refuses is asked for again once the stream of my mailbox opens, because another daemon may serve it.
async fn follow_messages(
    mail: WalkieTalkieClient,
    configuration: FollowConfiguration,
    scope: Scope,
    mut my_mail_opens: watch::Receiver<()>,
    arrived: to_the_window::UnboundedSender<Arrived>,
) {
    let say = |said: ScopeSaid| {
        let scope = scope.clone();
        let input = Input::Messages(MailInput::Scope { scope, said });
        // A window that is gone needs no input.
        let _ = arrived.unbounded_send(Arrived::now(input));
    };
    let ended = |error: &SubjectStreamError| ScopeSaid::Ended {
        reason: error.to_string(),
    };
    let open = || async {
        let mut stream = mail.follow_messages(&scope).await?;
        let first = stream.next().await.map_err(|error| (*error).clone())?;
        Ok((stream, first))
    };
    loop {
        my_mail_opens.mark_unchanged();
        let opened = open
            .retry(configuration.waits())
            .when(may_open_later)
            .notify(|error: &SubjectStreamError, _| {
                tracing::debug!("the messages of a safehouse are not followed: {error}");
                say(ended(error));
            })
            .await;
        let (mut stream, first) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                say(ended(&error));
                if my_mail_opens.changed().await.is_err() {
                    return;
                }
                continue;
            }
        };
        say(ScopeSaid::Message(first));
        loop {
            match stream.next().await {
                Ok(message) => say(ScopeSaid::Message(message)),
                Err(error) => {
                    say(ended(&error));
                    break;
                }
            }
        }
        // One that ends as soon as it is open is not opened over and over.
        tokio::time::sleep(configuration.first_wait).await;
    }
}

/// Whether the stream of a terminal, or of the messages of a scope, may open the next time. One of a subject that is not
/// there or is for others, or of a daemon of another version, does not. When the daemon could not find out who asks, it may
/// the next time: the app shows no token that could be wrong.
///
/// A change and the files of a worktree go by their [`change_refusal`], which gives up on one that the daemon closed.
pub(crate) fn may_open_later(error: &SubjectStreamError) -> bool {
    match error {
        SubjectStreamError::Unreachable
        | SubjectStreamError::Stopped
        | SubjectStreamError::NotProven
        | SubjectStreamError::Closed { .. } => true,
        SubjectStreamError::NotServed { .. }
        | SubjectStreamError::NotAllowed
        | SubjectStreamError::NotKnown
        | SubjectStreamError::TooLarge
        | SubjectStreamError::Unreadable => false,
    }
}

/// Why the daemon gave no answer of its own. One of another version than the app has none the next time either.
fn unsent_to_the_mail(unsent: &SendError) -> NoAnswer {
    let reason = unsent.to_string();
    match unsent {
        SendError::NotServed { .. } | SendError::Unreadable => NoAnswer::Refused { reason },
        SendError::Unreachable
        | SendError::Unanswered { .. }
        | SendError::NotRead { .. }
        | SendError::NotProven { .. }
        | SendError::Unavailable { .. } => NoAnswer::NotNow { reason },
    }
}

/// The beginning of the ID of each request of this window. The daemon sends the same request once, so no two windows may
/// have the same.
fn requests() -> String {
    const CHARACTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let drawn = (0..12).map(|_| char::from(CHARACTERS[rand::random_range(0..CHARACTERS.len())]));
    format!("hq-{}", drawn.collect::<String>())
}

fn reply_unsent(unsent: &SendError) -> Outcome {
    let reason = unsent.to_string();
    match reached(unsent) {
        Reached::Nobody => Outcome::NotAsked { reason },
        Reached::NotKnown => Outcome::NotKnown { reason },
    }
}

fn answer_unsent(unsent: &SendError) -> AnswerOutcome {
    let reason = unsent.to_string();
    match reached(unsent) {
        Reached::Nobody => AnswerOutcome::NotAsked { reason },
        Reached::NotKnown => AnswerOutcome::NotKnown { reason },
    }
}

fn looked_up(answer: Result<Result<OneQuestion, ReadQuestionError>, SendError>) -> LookedUp {
    match answer {
        Ok(Ok(OneQuestion::Over { over })) => LookedUp::IsOver {
            counts: over.counts().map(<[_]>::to_vec),
        },
        Ok(Ok(OneQuestion::Unreadable { .. })) => LookedUp::IsOver { counts: None },
        Ok(Ok(OneQuestion::Open { .. }) | Err(ReadQuestionError::NoSuchQuestion { .. })) => {
            LookedUp::IsNotOver
        }
        Ok(
            Ok(OneQuestion::Unknown)
            | Err(
                ReadQuestionError::NotYours
                | ReadQuestionError::NotRead { .. }
                | ReadQuestionError::Unknown,
            ),
        )
        | Err(_) => LookedUp::NotSaid,
    }
}

fn code_said(answer: Result<Result<OneQuestion, ReadQuestionError>, SendError>) -> CodeSaid {
    let reason = match answer {
        Ok(Ok(OneQuestion::Open { question })) => return CodeSaid::Code(question.question.code),
        Ok(Ok(OneQuestion::Over { over })) => return CodeSaid::Code(over.question.code),
        Ok(Ok(OneQuestion::Unreadable { reason })) => reason,
        Ok(Ok(OneQuestion::Unknown)) => "this app does not know what the daemon says".to_owned(),
        Ok(Err(error)) => error.to_string(),
        Err(error) => error.to_string(),
    };
    CodeSaid::NotRead { reason }
}

fn deletion_said(answer: Result<Result<(), DeleteQuestionError>, SendError>) -> DeletionOutcome {
    let reason = match answer {
        // Somebody else was faster.
        Ok(Ok(()) | Err(DeleteQuestionError::NoSuchQuestion { .. })) => {
            return DeletionOutcome::Deleted;
        }
        Ok(Err(DeleteQuestionError::NotYetForGood { reason, .. })) => {
            return DeletionOutcome::MayBeInTheArchive { reason };
        }
        Ok(Err(
            error @ (DeleteQuestionError::NotYours
            | DeleteQuestionError::Open { .. }
            | DeleteQuestionError::NotRead { .. }
            | DeleteQuestionError::Unknown),
        )) => error.to_string(),
        Err(error) => error.to_string(),
    };
    DeletionOutcome::NotDeleted { reason }
}

fn log_said(answer: Result<Result<LogPage, ReadLogError>, SendError>) -> LogSaid {
    match answer {
        Ok(Ok(page)) => LogSaid::Page(page),
        Ok(Err(ReadLogError::NotInIt { .. })) => LogSaid::NotInIt,
        Ok(Err(
            error @ (ReadLogError::NotYours | ReadLogError::NotRead { .. } | ReadLogError::Unknown),
        )) => LogSaid::NotRead {
            reason: error.to_string(),
        },
        Err(SendError::NotServed { .. }) => LogSaid::NotServed,
        Err(unsent) => LogSaid::NotRead {
            reason: unsent.to_string(),
        },
    }
}

/// Whether what I sent may have been carried out, though the daemon gave no answer of its own.
enum Reached {
    Nobody,
    NotKnown,
}

fn reached(unsent: &SendError) -> Reached {
    match unsent {
        SendError::Unreachable
        | SendError::NotServed { .. }
        | SendError::NotProven { .. }
        // The daemon did nothing with it, as with a field that it does not know.
        | SendError::NotRead { .. } => Reached::Nobody,
        SendError::Unanswered { .. }
        | SendError::Unreadable
        | SendError::Unavailable { .. } => Reached::NotKnown,
    }
}

fn not_replied(error: &ReplyError) -> Outcome {
    let reason = error.to_string();
    match error {
        ReplyError::NotKept { reason, .. } | ReplyError::EarlierNotRead { reason, .. } => {
            let reason = reason.clone();
            Outcome::NotKnown { reason }
        }
        ReplyError::EarlierDamaged { reason, .. } => {
            let reason = reason.clone();
            Outcome::Damaged { reason }
        }
        ReplyError::NoAddress
        | ReplyError::UnknownAddress { .. }
        | ReplyError::AmbiguousAddress { .. }
        | ReplyError::AddressesNotKnown { .. }
        | ReplyError::WorkspaceGone { .. }
        | ReplyError::ToYourself
        | ReplyError::EscalationToUser
        | ReplyError::NoSuchMessage { .. }
        | ReplyError::NoSuchSafehouse { .. }
        | ReplyError::NotValid { .. }
        | ReplyError::RequestUsed { .. }
        | ReplyError::SafehouseFull { .. }
        | ReplyError::MailboxFull { .. }
        | ReplyError::TooMany { .. }
        | ReplyError::NotRead { .. } => Outcome::Refused { reason },
    }
}

fn not_listed(error: &MessagesError) -> NoAnswer {
    let reason = error.to_string();
    match error {
        MessagesError::AddressesNotKnown { .. } | MessagesError::NotRead { .. } => {
            NoAnswer::NotNow { reason }
        }
        MessagesError::NotYours
        | MessagesError::UnknownAddress { .. }
        | MessagesError::AmbiguousAddress { .. }
        | MessagesError::WorkspaceGone { .. }
        | MessagesError::NoSuchSafehouse { .. } => NoAnswer::Refused { reason },
    }
}

fn not_found(error: &ListError) -> NoAnswer {
    let reason = error.to_string();
    match error {
        ListError::AddressesNotKnown { .. } | ListError::NotRead { .. } => {
            NoAnswer::NotNow { reason }
        }
        ListError::NoAddress
        | ListError::UnknownAddress { .. }
        | ListError::AmbiguousAddress { .. }
        | ListError::WorkspaceGone { .. }
        | ListError::NotYours { .. }
        | ListError::ScopeNotYours => NoAnswer::Refused { reason },
    }
}

fn not_marked(error: &MarkError) -> NoAnswer {
    let reason = error.to_string();
    match error {
        MarkError::AddressesNotKnown { .. } | MarkError::NotMarked { .. } => {
            NoAnswer::NotNow { reason }
        }
        MarkError::NotYours | MarkError::NotRead { .. } => NoAnswer::Refused { reason },
    }
}

/// The stream of the files of a worktree that is open, with its first message.
async fn open_files(
    workspaces: &WorkspacesClient,
    files: &FilesIn,
) -> Result<(WorktreeFilesStream, FilesMessage), SubjectStreamError> {
    let mut stream = workspaces.follow_worktree_files(files).await?;
    let first = stream.next().await.map_err(|error| (*error).clone())?;
    Ok((stream, first))
}

/// Whether a stream that was refused so is worth opening again. One that said too much would say as much again.
fn may_open_again(refusal: Refusal) -> bool {
    match refusal {
        Refusal::TooLarge => false,
        Refusal::Unreachable | Refusal::NotServed | Refusal::NotKnown | Refusal::Closed => true,
    }
}

/// Why the stream of a change did not open, as the state reads it.
fn change_refusal(error: &SubjectStreamError) -> Refusal {
    match error {
        SubjectStreamError::Unreachable | SubjectStreamError::Stopped => Refusal::Unreachable,
        SubjectStreamError::NotKnown => Refusal::NotKnown,
        // The app shows no token, so the daemon could not find out just now who asks.
        SubjectStreamError::NotProven => Refusal::Closed,
        SubjectStreamError::NotServed { .. }
        | SubjectStreamError::NotAllowed
        | SubjectStreamError::Closed { .. }
        | SubjectStreamError::Unreadable => Refusal::NotServed,
        SubjectStreamError::TooLarge => Refusal::TooLarge,
    }
}

/// Opens the stream of the inbox for the head `counts`, trying until it brings its first message, and hands on
/// every message until it ends.
async fn follow(
    review: ReviewClient,
    configuration: FollowConfiguration,
    counts: UnreadCounts,
    arrived: to_the_window::UnboundedSender<Arrived>,
) {
    let say = |input: Input| {
        // A window that is gone needs no input.
        let _ = arrived.unbounded_send(Arrived::now(with(counts, input)));
    };
    let waits = configuration.waits();
    let opened = (|| open(&review, counts))
        .retry(waits)
        .when(|error: &Exn<SubjectStreamError>| may_open_again(refusal(error)))
        .notify(|error: &Exn<SubjectStreamError>, _| {
            tracing::debug!("the stream of review did not open: {error:?}");
            say(Input::StreamRefused(refusal(error)));
        })
        .await;
    let (mut stream, first) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            tracing::info!("the stream of review is not followed: {error:?}");
            say(Input::StreamRefused(refusal(&error)));
            return;
        }
    };
    say(Input::Review(first));
    let rested = configuration.rests_after_it_opened();
    loop {
        match stream.next().await {
            Ok(message) => say(Input::Review(message)),
            Err(error) => {
                tracing::info!("the stream of review ended: {error:?}");
                let refusal = refusal(&error);
                say(match may_open_again(refusal) {
                    true => {
                        rested.await;
                        Input::StreamEnded
                    }
                    false => Input::StreamRefused(refusal),
                });
                return;
            }
        }
    }
}

/// A stream that is open, with its first message: a daemon that takes the stream and says nothing has not opened it.
async fn open(
    review: &ReviewClient,
    counts: UnreadCounts,
) -> exn::Result<(CountedInboxStream, InboxMessage), SubjectStreamError> {
    let mut stream = review.follow_inbox(unread(counts)).await?;
    let first = stream.next().await?;
    Ok((stream, first))
}

/// Why the stream of the inbox did not open, as the state reads it. Review knows the inbox for every head, so a
/// daemon that says it does not is of another version.
fn refusal(error: &SubjectStreamError) -> Refusal {
    match change_refusal(error) {
        Refusal::NotKnown => Refusal::NotServed,
        refusal @ (Refusal::Unreachable
        | Refusal::NotServed
        | Refusal::Closed
        | Refusal::TooLarge) => refusal,
    }
}

/// What the live state of the feature `F` becomes for the window.
struct Says<F: Feature> {
    message: fn(StreamMessage<F::State, F::Change>) -> Input,
    refused: fn(&StreamError) -> Input,
    ended: Input,
}

/// Opens the stream of the live state of `F` with `open`, trying until it brings its first message, and hands on every
/// message until it ends.
async fn follow_state<F: Feature, Opening>(
    open: impl Fn() -> Opening,
    says: Says<F>,
    configuration: FollowConfiguration,
    arrived: to_the_window::UnboundedSender<Arrived>,
) where
    Opening: Future<Output = exn::Result<LiveStream<F>, StreamError>>,
{
    let say = |input: Input| {
        // A window that is gone needs no input.
        let _ = arrived.unbounded_send(Arrived::now(input));
    };
    let waits = configuration.waits();
    let opened = (|| async {
        let mut stream = open().await?;
        let first = stream.next().await?;
        Ok((stream, first))
    })
    .retry(waits)
    .when(|error: &Exn<StreamError>| may_open_again(state_refusal(error)))
    .notify(|error: &Exn<StreamError>, _| {
        tracing::debug!(feature = F::NAME, "a stream did not open: {error:?}");
        say((says.refused)(error));
    })
    .await;
    let (mut stream, first) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            tracing::info!(feature = F::NAME, "a stream is not followed: {error:?}");
            say((says.refused)(&error));
            return;
        }
    };
    say((says.message)(first));
    let rested = configuration.rests_after_it_opened();
    loop {
        match stream.next().await {
            Ok(message) => say((says.message)(message)),
            Err(error) => {
                tracing::info!(feature = F::NAME, "a stream ended: {error:?}");
                say(match may_open_again(state_refusal(&error)) {
                    true => {
                        rested.await;
                        says.ended
                    }
                    false => (says.refused)(&error),
                });
                return;
            }
        }
    }
}

/// Why the stream of a live state did not open, as the state reads it.
fn state_refusal(error: &StreamError) -> Refusal {
    match error {
        StreamError::Unreachable | StreamError::Unanswered | StreamError::Stopped => {
            Refusal::Unreachable
        }
        StreamError::NotServed { .. }
        | StreamError::NotProven
        | StreamError::NotAllowed
        | StreamError::Closed { .. }
        | StreamError::Unreadable => Refusal::NotServed,
        StreamError::TooLarge => Refusal::TooLarge,
    }
}

/// Why the stream of the questions or of my mailbox did not open. What waited for me does so still when a daemon cannot read
/// it now, and the window does not say of such a one that none answers.
fn refusal_of_what_waits(error: &StreamError) -> Refusal {
    match error {
        StreamError::Closed { .. } => Refusal::Closed,
        error => state_refusal(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_daemon_or_with_an_older_one_the_command_to_run_is_named() {
        let older = SendError::NotServed {
            feature: "workspaces",
            operation: "start-workspace",
        };
        for error in [SendError::Unreachable, older] {
            let said = not_answered(&error, Path::new("/run/daemon.sock"), "start one");
            assert!(said.contains("`komrade daemon install`"), "{said}");
        }
    }

    #[test]
    fn a_message_whose_request_the_mail_has_already_counts_as_sent() {
        let used = ReplyError::RequestUsed {
            request: "hq-12345678".to_owned(),
        };
        assert_eq!(not_mailed(&used), Mailed::Damaged);
        let gone = ReplyError::NoAddress;
        assert!(matches!(not_mailed(&gone), Mailed::Refused { .. }));
    }

    #[test]
    fn the_first_line_of_what_was_taken_is_the_subject_of_its_message() {
        let (subject, body) = as_mail("2 stamps on komrade#104, at 4be1c07.\nRead all of them.");
        assert_eq!(subject.as_str(), "2 stamps on komrade#104, at 4be1c07.");
        assert_eq!(body.as_str(), "Read all of them.");

        let long = format!("{}\nRead it.", "é".repeat(LONGEST_SUBJECT + 1));
        let (subject, body) = as_mail(&long);
        assert_eq!(subject.as_str().chars().count(), LONGEST_SUBJECT);
        assert_eq!(body.as_str(), long, "nothing of it is lost");
    }

    #[test]
    fn a_reply_that_the_daemon_could_not_read_was_not_sent() {
        let reason = "unknown field `instead_of`".to_owned();
        let outcome = reply_unsent(&SendError::NotRead { reason });
        assert!(matches!(outcome, Outcome::NotAsked { .. }), "{outcome:?}");
    }

    #[test]
    fn a_daemon_that_cannot_read_my_mail_or_the_questions_now_serves_them_all_the_same() {
        let closed = StreamError::Closed {
            reason: "no snapshot".to_owned(),
        };
        assert_eq!(refusal_of_what_waits(&closed), Refusal::Closed);
        assert_eq!(state_refusal(&closed), Refusal::NotServed);
        assert_eq!(
            refusal_of_what_waits(&StreamError::Unreadable),
            Refusal::NotServed
        );
    }

    #[test]
    fn a_daemon_that_is_not_there_is_unreachable_and_one_of_another_version_does_not_serve() {
        assert_eq!(
            refusal(&SubjectStreamError::Unreachable),
            Refusal::Unreachable
        );
        assert_eq!(refusal(&SubjectStreamError::Stopped), Refusal::Unreachable);
        assert_eq!(
            refusal(&SubjectStreamError::NotServed {
                feature: "review",
                kind: "inbox",
            }),
            Refusal::NotServed
        );
        assert_eq!(refusal(&SubjectStreamError::NotKnown), Refusal::NotServed);
        assert_eq!(refusal(&SubjectStreamError::Unreadable), Refusal::NotServed);
        assert_eq!(
            refusal(&SubjectStreamError::Closed {
                reason: "no snapshot".to_owned(),
            }),
            Refusal::NotServed
        );
    }

    #[test]
    fn a_change_that_review_does_not_know_is_not_known_and_its_stream_is_refused_as_the_inbox_s_is()
    {
        assert_eq!(
            change_refusal(&SubjectStreamError::NotKnown),
            Refusal::NotKnown
        );
        assert_eq!(
            change_refusal(&SubjectStreamError::Unreachable),
            Refusal::Unreachable
        );
        assert_eq!(
            change_refusal(&SubjectStreamError::Stopped),
            Refusal::Unreachable
        );
        let not_served = SubjectStreamError::NotServed {
            feature: "review",
            kind: "change",
        };
        assert_eq!(change_refusal(&not_served), Refusal::NotServed);
        assert_eq!(
            change_refusal(&SubjectStreamError::Unreadable),
            Refusal::NotServed
        );
        assert_eq!(
            change_refusal(&SubjectStreamError::TooLarge),
            Refusal::TooLarge,
            "the next try would bring the same"
        );
    }

    #[test]
    fn a_subject_is_asked_for_again_when_the_daemon_does_not_know_who_asks_and_not_when_it_is_for_others()
     {
        assert_eq!(
            change_refusal(&SubjectStreamError::NotProven),
            Refusal::Closed
        );
        assert!(may_open_later(&SubjectStreamError::NotProven));
        assert_eq!(
            change_refusal(&SubjectStreamError::NotAllowed),
            Refusal::NotServed
        );
        assert!(!may_open_later(&SubjectStreamError::NotAllowed));
    }
}
