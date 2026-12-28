//! The terminals that the window is attached to: one task for each, which follows the bytes of a session on the daemon,
//! writes what I type there, and opens its stream again when that breaks off.

use std::collections::HashMap;
use std::time::Duration;

use backon::Retryable;
use exn::Exn;
use futures::channel::mpsc as to_the_window;
use komrade_hq_terminal::{AttachId, End, Size, SizeWeight, StreamSaid, TerminalInput, WhenDown};
use komrade_sessions_client::{
    Received, SessionId, SessionsClient, Sizing, StartTerminal, StartTerminalError,
    SubjectStreamError, TerminalEnd, TerminalReader, TerminalSize, TerminalView, TerminalWriter,
};
use tokio::sync::mpsc as from_the_window;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::follow::{Arrived, FollowConfiguration, not_answered};
use crate::hq::Input;

/// What a terminal writes within this time reaches the window as one: it draws no more often.
const FRAME: Duration = Duration::from_millis(8);

/// How long a terminal that the window let go of may take to write what I typed there last.
const LETS_GO_WITHIN: Duration = Duration::from_secs(1);

/// What the window asks of the task of one terminal.
#[derive(Debug)]
enum Asked {
    View(TerminalView),
    Write(Vec<u8>),
}

/// The task of one terminal, and the end that takes what the window asks of it. Letting go of that end is letting go
/// of the terminal.
struct Task {
    asks: from_the_window::UnboundedSender<Asked>,
    running: JoinHandle<()>,
}

/// The terminals that the window is attached to.
pub(crate) struct Attached {
    sessions: SessionsClient,
    configuration: FollowConfiguration,
    arrived: to_the_window::UnboundedSender<Arrived>,
    tasks: HashMap<AttachId, Task>,
}

impl Attached {
    pub fn new(
        sessions: SessionsClient,
        configuration: FollowConfiguration,
        arrived: to_the_window::UnboundedSender<Arrived>,
    ) -> Self {
        Self {
            sessions,
            configuration,
            arrived,
            tasks: HashMap::new(),
        }
    }

    pub fn attach(
        &mut self,
        attach: AttachId,
        session: SessionId,
        size: Size,
        weight: SizeWeight,
        when_down: WhenDown,
    ) {
        let (asks, asked) = from_the_window::unbounded_channel();
        // The ones that ended by themselves.
        self.tasks.retain(|_, task| !task.running.is_finished());
        let following = Following {
            attach,
            session,
            sessions: self.sessions.clone(),
            configuration: self.configuration.clone(),
            arrived: self.arrived.clone(),
        };
        let running = tokio::spawn(following.run(view(size, weight), when_down, asked));
        self.tasks.insert(attach, Task { asks, running });
    }

    pub fn resize(&self, attach: AttachId, size: Size, weight: SizeWeight) {
        self.ask(attach, Asked::View(view(size, weight)));
    }

    pub fn write(&self, attach: AttachId, bytes: Vec<u8>) {
        self.ask(attach, Asked::Write(bytes));
    }

    pub fn detach(&mut self, attach: AttachId) {
        let Some(Task { asks, running }) = self.tasks.remove(&attach) else {
            return;
        };
        drop(asks);
        // One whose program takes nothing would hold the terminal until it does.
        let abort = running.abort_handle();
        tokio::spawn(async move {
            if tokio::time::timeout(LETS_GO_WITHIN, running).await.is_err() {
                abort.abort();
            }
        });
    }

    fn ask(&self, attach: AttachId, asked: Asked) {
        if let Some(task) = self.tasks.get(&attach) {
            // One that just ended needs nothing any more, and the window hears that it did.
            let _ = task.asks.send(asked);
        }
    }
}

fn view(size: Size, weight: SizeWeight) -> TerminalView {
    TerminalView {
        size: TerminalSize::new(size.columns(), size.rows())
            .expect("the window has at least one cell of a terminal"),
        sizing: match weight {
            SizeWeight::Decides => Sizing::Fits,
            SizeWeight::GivesWay => Sizing::GivesWay,
        },
    }
}

/// How a stream that was open came to its end.
enum Over {
    Ended(End),
    BrokeOff {
        reason: String,
    },
    /// The window let go of it.
    LetGo,
}

/// The task of one terminal.
struct Following {
    attach: AttachId,
    session: SessionId,
    sessions: SessionsClient,
    configuration: FollowConfiguration,
    arrived: to_the_window::UnboundedSender<Arrived>,
}

impl Following {
    /// Follows the terminal, drawn as `view` says, until it ends or the window lets go of it.
    async fn run(
        self,
        mut view: TerminalView,
        when_down: WhenDown,
        mut asked: from_the_window::UnboundedReceiver<Asked>,
    ) {
        if when_down == WhenDown::StartsIt
            && let Err(reason) = self.start().await
        {
            return self.say(StreamSaid::Ended(End::NotShown { reason }));
        }
        loop {
            let mut latest = view;
            let opened = tokio::select! {
                biased;
                () = until_let_go(&mut asked, &mut latest) => return,
                opened = self.open(view) => opened,
            };
            let (reader, writer, first) = match opened {
                Ok(opened) => opened,
                Err(error) => {
                    tracing::info!(session = %self.session, "a terminal is not followed: {error:?}");
                    return self.say(StreamSaid::Ended(why_not(&error)));
                }
            };
            // What I typed while nothing was open went nowhere, and is not typed now.
            while let Ok(asked) = asked.try_recv() {
                if let Asked::View(view) = asked {
                    latest = view;
                }
            }
            let is_another = latest != view;
            view = latest;
            self.say(StreamSaid::Opened);
            let over = tokio::select! {
                over = self.read(reader, first) => over,
                over = write(writer, is_another.then_some(view), &mut asked, &mut latest) => over,
            };
            view = latest;
            match over {
                Over::LetGo => return,
                Over::Ended(end) => return self.say(StreamSaid::Ended(end)),
                Over::BrokeOff { reason } => {
                    self.say(StreamSaid::Lost { reason });
                    // One that opens and breaks off at once would be opened again without end.
                    tokio::time::sleep(self.configuration.first_wait).await;
                }
            }
        }
    }

    fn say(&self, said: StreamSaid) {
        let attach = self.attach;
        let input = Input::Terminal(TerminalInput::Stream { attach, said });
        // A window that is gone needs no input.
        let _ = self.arrived.unbounded_send((input, chrono::Utc::now()));
    }

    /// Starts the terminal of the session again, or says why it does not run.
    async fn start(&self) -> Result<(), String> {
        let id = self.session.clone();
        match self.sessions.start_terminal(StartTerminal { id }).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(refused @ StartTerminalError::StartedNotKept { .. })) => {
                tracing::warn!(session = %self.session, "{refused}");
                Ok(())
            }
            Ok(Err(refused)) => Err(refused.to_string()),
            Err(error) => {
                let socket = &self.configuration.socket;
                Err(not_answered(&error, socket, "start a terminal again"))
            }
        }
    }

    /// Opens the stream, trying until it brings its first bytes or its end: a daemon that takes the stream and says
    /// nothing has not opened it.
    async fn open(
        &self,
        view: TerminalView,
    ) -> exn::Result<(TerminalReader, TerminalWriter, Received<TerminalEnd>), SubjectStreamError>
    {
        (|| async {
            let id = self.session.clone();
            let (mut reader, writer) = self.sessions.follow_terminal(id, view).await?;
            let first = reader.next().await?;
            Ok((reader, writer, first))
        })
        .retry(self.configuration.waits())
        .when(|error: &Exn<SubjectStreamError>| is_tried_again(error))
        .notify(|error: &Exn<SubjectStreamError>, _| {
            tracing::debug!(session = %self.session, "a terminal did not open: {error:?}");
            let reason = reason(error);
            self.say(StreamSaid::Lost { reason });
        })
        .await
    }

    /// Hands on what the terminal writes, `first` first, until its stream is over. What comes within one [`FRAME`] is
    /// handed on as one.
    async fn read(&self, mut reader: TerminalReader, first: Received<TerminalEnd>) -> Over {
        let mut waiting = Vec::new();
        let mut next_frame = Instant::now();
        let mut received: exn::Result<_, SubjectStreamError> = Ok(first);
        loop {
            match received {
                Ok(Received::Bytes(bytes)) => waiting.extend(bytes),
                Ok(Received::Ended(end)) => {
                    self.hand_on(&mut waiting);
                    return Over::Ended(ended(end));
                }
                Err(error) => {
                    self.hand_on(&mut waiting);
                    return broke_off(&error);
                }
            }
            loop {
                tokio::select! {
                    biased;
                    () = tokio::time::sleep_until(next_frame), if !waiting.is_empty() => {
                        self.hand_on(&mut waiting);
                        next_frame = Instant::now() + FRAME;
                    }
                    next = reader.next() => {
                        received = next;
                        break;
                    }
                }
            }
        }
    }

    fn hand_on(&self, waiting: &mut Vec<u8>) {
        if !waiting.is_empty() {
            self.say(StreamSaid::Bytes(std::mem::take(waiting)));
        }
    }
}

/// Writes what the window asks, after telling the terminal that it is drawn as `first` says when there is one, until
/// the window lets go. `latest` is how it was last told to be drawn. A stream that is over takes nothing more, and its
/// reader says why.
async fn write(
    mut writer: TerminalWriter,
    first: Option<TerminalView>,
    asked: &mut from_the_window::UnboundedReceiver<Asked>,
    latest: &mut TerminalView,
) -> Over {
    let mut next = first.map(Asked::View);
    loop {
        let asked = match next.take() {
            Some(first) => first,
            None => match asked.recv().await {
                Some(asked) => asked,
                None => {
                    writer.close().await;
                    return Over::LetGo;
                }
            },
        };
        let written = match asked {
            Asked::View(view) => {
                *latest = view;
                writer.change_view(&view).await
            }
            Asked::Write(bytes) => writer.write(&bytes).await,
        };
        if written.is_err() {
            return std::future::pending().await;
        }
    }
}

/// Waits until the window lets go, and keeps the `latest` view that it asked for meanwhile. What I type is dropped.
async fn until_let_go(
    asked: &mut from_the_window::UnboundedReceiver<Asked>,
    latest: &mut TerminalView,
) {
    while let Some(asked) = asked.recv().await {
        if let Asked::View(view) = asked {
            *latest = view;
        }
    }
}

/// Whether a stream that did not open may open later. One of a session that is not there, or of a daemon of another
/// version, does not.
fn is_tried_again(error: &SubjectStreamError) -> bool {
    match error {
        SubjectStreamError::Unreachable
        | SubjectStreamError::Stopped
        | SubjectStreamError::Closed { .. } => true,
        SubjectStreamError::NotKnown
        | SubjectStreamError::NotServed { .. }
        | SubjectStreamError::Unreadable => false,
    }
}

/// How a stream that was open is over, when its reader failed with `error`.
fn broke_off(error: &SubjectStreamError) -> Over {
    match is_tried_again(error) {
        true => Over::BrokeOff {
            reason: reason(error),
        },
        false => Over::Ended(why_not(error)),
    }
}

fn why_not(error: &SubjectStreamError) -> End {
    match error {
        SubjectStreamError::NotKnown => End::SessionEnded,
        error => End::NotShown {
            reason: reason(error),
        },
    }
}

fn reason(error: &SubjectStreamError) -> String {
    match error {
        SubjectStreamError::Unreachable => "the daemon does not answer".to_owned(),
        SubjectStreamError::NotServed { .. } => {
            "the daemon is older than this app. Start it again with this komrade.".to_owned()
        }
        SubjectStreamError::Closed { reason } => reason.clone(),
        error => error.to_string(),
    }
}

fn ended(end: TerminalEnd) -> End {
    match end {
        TerminalEnd::SessionEnded => End::SessionEnded,
        TerminalEnd::Detached => End::Detached,
        TerminalEnd::NotShown { reason } => End::NotShown { reason },
    }
}
