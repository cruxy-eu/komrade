//! The terminals that the window is attached to: one task for each, which follows the bytes of a session on the daemon,
//! writes what I type there, and opens its stream again when that breaks off.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use backon::{BackoffBuilder, ExponentialBackoff, ExponentialBuilder, Retryable};
use exn::Exn;
use futures::channel::mpsc as to_the_window;
use komrade_hq_terminal::{AttachId, End, Size, SizeWeight, StreamSaid, TerminalInput, WhenDown};
use komrade_sessions_client::{
    Lasts, Received, SessionId, SessionsClient, Sizing, StartTerminal, StartTerminalError,
    SubjectStreamError, TerminalEnd, TerminalReader, TerminalSize, TerminalView, TerminalWriter,
};
use tokio::sync::{Semaphore, mpsc as from_the_window};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::follow::{Arrived, Batch, FollowConfiguration, START_THE_NEW_DAEMON, not_answered};
use crate::hq::Input;

/// What a terminal writes within this time reaches the window as one: it draws no more often.
const FRAME: Duration = Duration::from_millis(8);

/// A batch of what a terminal writes is about as large as this at most.
const LARGEST_BATCH: usize = 64 * 1024;

/// A stream that was open for this long did not break off at once: the next one is opened soon again.
const STANDS_AFTER: Duration = Duration::from_secs(30);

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

/// A stream that is open, with the first that it brought.
type Opened = (TerminalReader, TerminalWriter, Received<TerminalEnd>);

/// Why there is no stream yet.
enum NotOpened {
    /// The daemon could not attach to the terminal just now, which passes by itself.
    ForNow {
        reason: String,
    },
    Ended(End),
}

/// How long to wait before a stream that broke off is opened again. Each attach runs the hooks that I gave tmux, so the
/// wait grows while the streams do not stay open.
struct Reopening {
    waits: ExponentialBuilder,
    next: ExponentialBackoff,
}

impl Reopening {
    fn new(waits: ExponentialBuilder) -> Self {
        let next = waits.build();
        Self { waits, next }
    }

    /// How long to wait after a stream that was open for `open_for`.
    fn after(&mut self, open_for: Duration) -> Duration {
        if open_for >= STANDS_AFTER {
            self.next = self.waits.build();
        }
        // It has no end.
        self.next.next().unwrap_or_default()
    }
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
        let mut reopening = Reopening::new(self.configuration.waits());
        loop {
            let mut latest = view;
            let opened = tokio::select! {
                biased;
                () = until_let_go(&mut asked, &mut latest) => return,
                opened = self.open(view) => opened,
            };
            let (reader, writer, first) = match opened {
                Ok(opened) => opened,
                Err(end) => return self.say(StreamSaid::Ended(end)),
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
            let opened_at = Instant::now();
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
                    let wait = tokio::time::sleep(reopening.after(opened_at.elapsed()));
                    tokio::select! {
                        biased;
                        () = until_let_go(&mut asked, &mut view) => return,
                        () = wait => {}
                    }
                }
            }
        }
    }

    fn say(&self, said: StreamSaid) {
        // A window that is gone needs no input.
        let _ = self.arrived.unbounded_send(self.arrives(said));
    }

    fn arrives(&self, said: StreamSaid) -> Arrived {
        let attach = self.attach;
        Arrived::now(Input::Terminal(TerminalInput::Stream { attach, said }))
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

    /// Opens the stream. While the terminal cannot be shown for now it tries again, as often as the configuration says.
    async fn open(&self, view: TerminalView) -> Result<Opened, End> {
        let opened = (|| self.attaches(view))
            .retry(self.configuration.waits_to_attach())
            .when(|not_opened: &NotOpened| match not_opened {
                NotOpened::ForNow { .. } => true,
                NotOpened::Ended(_) => false,
            })
            .notify(|not_opened: &NotOpened, _| match not_opened {
                NotOpened::ForNow { reason } => {
                    tracing::debug!(session = %self.session, "a terminal is not shown: {reason}");
                    let reason = reason.clone();
                    self.say(StreamSaid::Lost { reason });
                }
                NotOpened::Ended(_) => {}
            })
            .await;
        opened.map_err(|not_opened| match not_opened {
            NotOpened::ForNow { reason } => End::NotShown { reason },
            NotOpened::Ended(end) => end,
        })
    }

    async fn attaches(&self, view: TerminalView) -> Result<Opened, NotOpened> {
        match self.reach(view).await {
            Ok((
                _,
                _,
                Received::Ended(TerminalEnd::NotShown {
                    reason,
                    lasts: Lasts::ForNow,
                }),
            )) => Err(NotOpened::ForNow { reason }),
            Ok(opened) => Ok(opened),
            Err(error) => {
                tracing::info!(session = %self.session, "a terminal is not followed: {error:?}");
                Err(NotOpened::Ended(why_not(&error)))
            }
        }
    }

    /// Tries until the stream brings its first bytes or its end: a daemon that takes the stream and says nothing has not
    /// opened it.
    async fn reach(&self, view: TerminalView) -> exn::Result<Opened, SubjectStreamError> {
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
    /// handed on as one. While the window has not taken one in, nothing more is read, so the session waits for it.
    async fn read(&self, mut reader: TerminalReader, first: Received<TerminalEnd>) -> Over {
        let room = Arc::new(Semaphore::new(1));
        let mut waiting = Vec::new();
        let mut next_frame = Instant::now();
        let mut received: exn::Result<_, SubjectStreamError> = Ok(first);
        loop {
            match received {
                Ok(Received::Bytes(bytes)) => waiting.extend(bytes),
                Ok(Received::Ended(end)) => {
                    self.hand_on(&mut waiting, &room).await;
                    return Over::Ended(ended(end));
                }
                Err(error) => {
                    self.hand_on(&mut waiting, &room).await;
                    return broke_off(&error);
                }
            }
            if waiting.len() >= LARGEST_BATCH {
                next_frame = Instant::now();
            }
            loop {
                tokio::select! {
                    biased;
                    () = tokio::time::sleep_until(next_frame), if !waiting.is_empty() => {
                        self.hand_on(&mut waiting, &room).await;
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

    /// Hands on what is `waiting`, once the window took in the batch before it, which gives its place in `room` back.
    async fn hand_on(&self, waiting: &mut Vec<u8>, room: &Arc<Semaphore>) {
        if waiting.is_empty() {
            return;
        }
        let permit = Arc::clone(room).acquire_owned().await;
        let batch = permit.ok().map(|_permit| Batch { _permit });
        let said = StreamSaid::Bytes(std::mem::take(waiting));
        let _ = self.arrived.unbounded_send(Arrived {
            batch,
            ..self.arrives(said)
        });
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
        let now = match next.take() {
            Some(now) => now,
            None => match asked.recv().await {
                Some(now) => now,
                None => {
                    writer.close().await;
                    return Over::LetGo;
                }
            },
        };
        let written = match now {
            Asked::View(view) => {
                let (last, after) = last_of(view, asked);
                *latest = last;
                next = after;
                writer.change_view(&last).await
            }
            Asked::Write(bytes) => writer.write(&bytes).await,
        };
        if written.is_err() {
            return std::future::pending().await;
        }
    }
}

/// The last of `view` and those that wait right after it, and what the window asks next when that waits too. Each move of
/// a line between two panes asks for one, and a daemon that is slow would draw them all one after the other.
fn last_of(
    mut view: TerminalView,
    asked: &mut from_the_window::UnboundedReceiver<Asked>,
) -> (TerminalView, Option<Asked>) {
    while let Ok(next) = asked.try_recv() {
        match next {
            Asked::View(later) => view = later,
            Asked::Write(_) => return (view, Some(next)),
        }
    }
    (view, None)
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
        | SubjectStreamError::NotProven
        | SubjectStreamError::Closed { .. } => true,
        SubjectStreamError::NotKnown
        | SubjectStreamError::NotAllowed
        | SubjectStreamError::NotServed { .. }
        | SubjectStreamError::TooLarge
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
            format!("the daemon is older than this app. {START_THE_NEW_DAEMON}")
        }
        SubjectStreamError::Closed { reason } => reason.clone(),
        error => error.to_string(),
    }
}

fn ended(end: TerminalEnd) -> End {
    match end {
        TerminalEnd::SessionEnded => End::SessionEnded,
        TerminalEnd::Detached => End::Detached,
        // How long it lasts counts only until the terminal is shown, in `attaches`. One that broke off later waits for me.
        TerminalEnd::NotShown { reason, lasts: _ } => End::NotShown { reason },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_is_tried_again_when_the_daemon_does_not_know_who_asks_and_not_when_it_is_for_others()
     {
        assert!(is_tried_again(&SubjectStreamError::NotProven));
        assert!(!is_tried_again(&SubjectStreamError::NotAllowed));
    }

    #[test]
    fn of_the_sizes_that_wait_after_each_other_the_last_one_counts_and_what_i_typed_keeps_its_place()
     {
        let (asks, mut asked) = from_the_window::unbounded_channel();
        let of = |columns| {
            let size = Size::new(columns, 24).expect("a size");
            view(size, SizeWeight::Decides)
        };
        let typed = || Asked::Write(b"x".to_vec());
        for next in [
            Asked::View(of(81)),
            Asked::View(of(82)),
            typed(),
            Asked::View(of(83)),
        ] {
            asks.send(next).expect("it is heard");
        }

        let (view, next) = last_of(of(80), &mut asked);
        assert_eq!(view, of(82));
        assert!(matches!(next, Some(Asked::Write(_))));

        let (view, next) = last_of(view, &mut asked);
        assert_eq!(view, of(83));
        assert!(next.is_none());
    }

    #[test]
    fn a_stream_that_breaks_off_again_and_again_is_opened_ever_later_until_one_stays_open() {
        let mut reopening = Reopening::new(FollowConfiguration::new("daemon.sock").waits());
        let mut after = |open_for| reopening.after(open_for).as_millis();
        let at_once = Duration::from_millis(20);
        let waits: Vec<u128> = (0..6).map(|_| after(at_once)).collect();
        assert_eq!(waits, [500, 1000, 2000, 4000, 5000, 5000]);
        assert_eq!(after(STANDS_AFTER), 500);
        assert_eq!(after(at_once), 1000);
    }
}
