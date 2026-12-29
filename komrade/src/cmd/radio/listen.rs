//! `komrade radio listen`: every message as it is sent, for me alone.
//!
//! What to show and what to ask for is [`Listening`]'s. This follows its stream, asks the daemon, and prints.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::io::{self, Write};
use std::result::Result;
use std::time::Duration;

use backon::{BackoffBuilder, ExponentialBackoff, ExponentialBuilder};
use chrono::Local;
use clap::Args;
use komrade_agents::{LineWidth, message_text};
use komrade_control_api::StreamMessage;
use komrade_control_client::{SendError as Unsent, SubjectStreamError};
use komrade_machine::prelude::{self, *};
use komrade_walkie_talkie_client::{
    Address, KeptMessage, ListMessages, ListedMessages, MessagesError, MessagesOf, NewestChange,
    SafehouseId, Scope, Since, Timestamp,
};
use komrade_walkie_talkie_listening::{Heard, Listening, Notice, Step};
use serde::Serialize;

use super::{Radio, RadioArgs, RadioOutput, line_width, messages, to_read};
use crate::cmd::CmdError;
use crate::cmd::asking::Asks;

/// How many messages are asked for at once.
const AT_ONCE: usize = 100;

/// How long a daemon that went away is left alone at most, before the next try.
const LONGEST_PAUSE: Duration = Duration::from_secs(5);

const SHORTEST_PAUSE: Duration = Duration::from_millis(250);

/// Arguments for `komrade radio listen`.
#[derive(Args)]
pub struct RadioListenArgs {
    /// Whom to listen to: a session, as `claude@kp/0.19/api`, a workspace, as `kp/0.19/api`, or a safehouse, as `sh-7f3a9c-813`. Everything on this daemon when it is left out
    pub to: Option<String>,

    /// How many of the last messages to print first
    #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u16).range(0..=1000))]
    pub last: u16,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Print each message as it is sent, until Ctrl-C, and mark nothing.
pub async fn radio_listen(args: RadioListenArgs) -> prelude::Result<(), CmdError> {
    listen_as(Asks::from_env()?, args).await
}

async fn listen_as(asks: Asks, args: RadioListenArgs) -> prelude::Result<(), CmdError> {
    // The daemon refuses a session too.
    if asks != Asks::Me {
        bail!(CmdError::failed(
            "Nothing is listened to: listening is for the user alone. `komrade radio check` has the mail of this session."
        ));
    }
    let radio = Radio::tuned(args.radio.daemon, asks).await?;
    let printed = Printed {
        to: io::stdout(),
        output: args.radio.output,
        width: Box::new(line_width),
    };
    // Ctrl-C ends the process as it ends any other, also while nobody takes the lines: there is nothing to put away.
    match listen(&radio, args.to, args.last.into(), printed).await {
        Stopped::NobodyReads => Ok(()),
        Stopped::Failed(error) => Err(error.into()),
    }
}

/// Why nothing is listened to any more.
#[derive(Debug)]
enum Stopped {
    /// Whatever read the lines is gone, as `head` is after its last one.
    NobodyReads,
    Failed(CmdError),
}

impl From<io::Error> for Stopped {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::BrokenPipe => Self::NobodyReads,
            _ => Self::Failed(CmdError::failed(format!(
                "The messages cannot be printed: {error}"
            ))),
        }
    }
}

/// Why the daemon is not heard now.
enum Broken {
    /// It may be back later.
    Lost(String),
    ForGood(Stopped),
}

impl From<io::Error> for Broken {
    fn from(error: io::Error) -> Self {
        Self::ForGood(error.into())
    }
}

fn ended(why: impl std::fmt::Display) -> Broken {
    let why = format!("Listening ended: {why}.");
    Broken::ForGood(Stopped::Failed(CmdError::failed(why)))
}

/// Listens until nobody reads what is `printed`, or it is certain that no daemon will serve this.
async fn listen<W: Write>(
    radio: &Radio,
    to: Option<String>,
    last: usize,
    printed: Printed<W>,
) -> Stopped {
    let (mut listener, mut steps) = match Listener::start(radio, to, last, printed).await {
        Ok(started) => started,
        Err(stopped) => return stopped,
    };
    loop {
        let reason = match listener.follow(std::mem::take(&mut steps)).await {
            Ok(never) => match never {},
            Err(Broken::Lost(reason)) => reason,
            Err(Broken::ForGood(stopped)) => return stopped,
        };
        steps = listener.listening.handle(Heard::Lost { reason });
        // What is left to say does not wait for the daemon.
        if let Err(Broken::ForGood(stopped)) = listener.carry_out(std::mem::take(&mut steps)).await
        {
            return stopped;
        }
        tokio::time::sleep(listener.pauses.next().unwrap_or(LONGEST_PAUSE)).await;
    }
}

struct Listener<'a, W> {
    radio: &'a Radio,
    listening: Listening,
    pauses: ExponentialBackoff,
    printed: Printed<W>,
}

impl<'a, W: Write> Listener<'a, W> {
    async fn start(
        radio: &'a Radio,
        to: Option<String>,
        last: usize,
        mut printed: Printed<W>,
    ) -> Result<(Self, Vec<Step>), Stopped> {
        let of = match to {
            None => MessagesOf::Scope(Scope::Everything),
            Some(to) => match to.parse::<SafehouseId>() {
                Ok(id) => MessagesOf::Scope(Scope::Safehouse { id }),
                Err(_) => MessagesOf::Typed {
                    near: radio.near().await,
                    typed: to,
                },
            },
        };
        let list = ListMessages {
            of,
            // When the last one came is said also when none is asked for.
            since: Since::Last(last.max(1)),
            most: AT_ONCE,
        };
        let failed = |error| Stopped::Failed(error);
        let first = radio.daemon.walkie_talkie().messages(&list).await;
        let mut first = first
            .map_err(|error| failed(radio.unread(&error)))?
            .map_err(|refused| {
                failed(CmdError::failed(format!(
                    "Nothing is listened to: {refused}."
                )))
            })?;
        let mut before = None;
        let come = (last > 0).then(|| first.messages.len() + first.left);
        if last == 0 {
            let message = first.messages.pop().and_then(|it| it.message);
            before = message.map(|it| it.sent_at);
            first.after = first.newest.unwrap_or(0);
        }
        printed.notice(&Said::listening(&first, come, before))?;
        let (listening, steps) = Listening::start(first);
        let listener = Self {
            radio,
            listening,
            pauses: pauses(),
            printed,
        };
        Ok((listener, steps))
    }

    /// Carries out `steps`, and then follows the stream for as long as it lasts.
    async fn follow(&mut self, steps: Vec<Step>) -> Result<Infallible, Broken> {
        self.carry_out(steps).await?;
        let client = self.radio.daemon.walkie_talkie();
        let stream = client.follow_messages(self.listening.scope()).await;
        let mut stream = stream.map_err(stream_ended)?;
        loop {
            let heard = match stream.next().await {
                Ok(StreamMessage::Snapshot(now)) => Heard::Opened(now.state.position),
                Ok(StreamMessage::Resync(now)) => Heard::Newest(now.state.position),
                Ok(StreamMessage::Change(change)) => match change.change {
                    NewestChange::Newest { position } => Heard::Newest(Some(position)),
                },
                Err(error) => return Err(stream_ended((*error).clone())),
            };
            let steps = self.listening.handle(heard);
            self.carry_out(steps).await?;
            self.pauses = pauses();
        }
    }

    async fn carry_out(&mut self, steps: Vec<Step>) -> Result<(), Broken> {
        let mut steps = VecDeque::from(steps);
        while let Some(step) = steps.pop_front() {
            match step {
                Step::Show(kept) => self.printed.message(&kept)?,
                Step::Say(notice) => self.printed.notice(&notice.into())?,
                Step::Ask(list) => {
                    let messages = self.ask(&list).await?;
                    steps.extend(self.listening.handle(Heard::Messages(Box::new(messages))));
                }
            }
        }
        Ok(())
    }

    async fn ask(&self, list: &ListMessages) -> Result<ListedMessages, Broken> {
        let client = self.radio.daemon.walkie_talkie();
        let answer = client.messages(list).await.map_err(|error| match error {
            Unsent::Unreachable | Unsent::Unanswered { .. } => {
                Broken::Lost("the daemon does not answer".to_owned())
            }
            Unsent::Unavailable { .. } => {
                Broken::Lost("the daemon runs, but its mail does not".to_owned())
            }
            error => ended(error),
        })?;
        answer.map_err(|refused| match refused {
            MessagesError::NotRead { .. } | MessagesError::AddressesNotKnown { .. } => {
                Broken::Lost(refused.to_string())
            }
            refused => ended(refused),
        })
    }
}

fn stream_ended(error: SubjectStreamError) -> Broken {
    match error {
        SubjectStreamError::Unreachable => Broken::Lost("the daemon does not answer".to_owned()),
        SubjectStreamError::Stopped => Broken::Lost("the daemon stopped".to_owned()),
        SubjectStreamError::Closed { reason } => {
            Broken::Lost(format!("the daemon ended the stream: {reason}"))
        }
        SubjectStreamError::NotKnown => {
            ended("the daemon does not know this safehouse any more, so its archive is older")
        }
        error => ended(error),
    }
}

fn pauses() -> ExponentialBackoff {
    ExponentialBuilder::default()
        .with_min_delay(SHORTEST_PAUSE)
        .with_max_delay(LONGEST_PAUSE)
        .without_max_times()
        .build()
}

/// What is printed next to the messages, as `-o json` has it.
#[derive(Debug, Serialize)]
#[serde(tag = "notice", rename_all = "kebab-case")]
enum Said {
    Listening {
        #[serde(flatten)]
        scope: Scope,
        #[serde(skip_serializing_if = "Option::is_none")]
        address: Option<Address>,
        /// How many of the last messages come first, when some were asked for.
        #[serde(skip_serializing_if = "Option::is_none")]
        last: Option<usize>,
        /// When the last message before that came, when none is shown.
        #[serde(skip_serializing_if = "Option::is_none")]
        before: Option<Timestamp>,
    },
    Lost {
        reason: String,
    },
    Back {
        came: usize,
    },
    Older,
    Renamed {
        from: Address,
        to: Address,
    },
}

impl From<Notice> for Said {
    fn from(notice: Notice) -> Self {
        match notice {
            Notice::Lost { reason } => Self::Lost { reason },
            Notice::Back { came } => Self::Back { came },
            Notice::Older => Self::Older,
            Notice::Renamed { from, to } => Self::Renamed { from, to },
        }
    }
}

impl Said {
    fn listening(first: &ListedMessages, last: Option<usize>, before: Option<Timestamp>) -> Self {
        Self::Listening {
            scope: first.scope.clone(),
            address: first.address.clone(),
            last,
            before,
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Listening {
                scope,
                address,
                last,
                before,
            } => {
                let to = match (address, scope) {
                    (Some(address), _) => address.to_string(),
                    (None, Scope::Safehouse { id }) => id.to_string(),
                    (None, _) => "everything on this daemon".to_owned(),
                };
                let before = match (before, last) {
                    (Some(before), _) => {
                        let before = before.with_timezone(&Local).format("%Y-%m-%d %H:%M");
                        format!(
                            " The last message before that came at {before}: --last 10 shows the last ten."
                        )
                    }
                    (None, None) => String::new(),
                    (None, Some(0)) => " No message came before that.".to_owned(),
                    (None, Some(1)) => " The last message first.".to_owned(),
                    (None, Some(last)) => format!(" The last {last} messages first."),
                };
                format!(
                    "Listening to {to}.{before} Lines that start with \">\" are what the sender wrote."
                )
            }
            Self::Lost { reason } => {
                format!("Lost contact: {reason}. Listening goes on as soon as it is back.")
            }
            Self::Back { came: 0 } => "Back on the air. No message came meanwhile.".to_owned(),
            Self::Back { came } => {
                format!("Back on the air. {} came meanwhile:", messages(*came))
            }
            Self::Older => "The archive of the daemon is older than what is shown above. Listening goes on from \
                            its last message."
                .to_owned(),
            Self::Renamed { from, to } => format!("{from} is called {to} now."),
        }
    }
}

/// Where the lines go, and how they look. A line of komrade's starts with `-- `, and one of a sender with `> `.
struct Printed<W> {
    to: W,
    output: RadioOutput,
    /// How wide the lines may be now: the terminal may get another width while this runs.
    width: Box<dyn Fn() -> LineWidth + std::marker::Send + Sync>,
}

impl<W: Write> Printed<W> {
    fn message(&mut self, kept: &KeptMessage) -> io::Result<()> {
        if self.output == RadioOutput::Json {
            return self.document(kept);
        }
        match &kept.message {
            Some(message) => {
                let [message] = &to_read(std::slice::from_ref(message))[..] else {
                    return Ok(());
                };
                let text = message_text(message, (self.width)());
                self.line(&format!("\n{text}"))
            }
            None => self.line(&format!(
                "\n-- The message with the number {} cannot be read. The log of the daemon says why.",
                kept.position
            )),
        }
    }

    fn notice(&mut self, said: &Said) -> io::Result<()> {
        /// A notice, and when it was given.
        #[derive(Serialize)]
        struct At<'a> {
            #[serde(flatten)]
            said: &'a Said,
            at: Timestamp,
        }
        let at = chrono::Utc::now();
        match self.output {
            RadioOutput::Json => self.document(&At { said, at }),
            RadioOutput::Text => {
                let at = at.with_timezone(&Local).format("%H:%M:%S");
                self.line(&format!("-- {at}  {}", said.text()))
            }
        }
    }

    /// One document on one line, so that whoever reads them knows where each ends.
    fn document(&mut self, document: &impl Serialize) -> io::Result<()> {
        let document = serde_json::to_string(document).map_err(io::Error::other)?;
        self.line(&document)
    }

    fn line(&mut self, line: &str) -> io::Result<()> {
        writeln!(self.to, "{line}")?;
        self.to.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use komrade_control_server::ControlServer;
    use komrade_walkie_talkie::MemoryMailStore;
    use komrade_walkie_talkie_client::{MailText, Reply, Send, SendKind};
    use serde_json::Value;
    use tokio::sync::Notify;

    use super::*;
    use crate::cmd::local_daemon::tests::{at, soon};
    use crate::cmd::radio::Tried;
    use crate::cmd::radio::tests::{both_at, mail_at};

    /// What was printed, for a test that waits for more of it.
    #[derive(Clone, Default)]
    struct Paper {
        text: Arc<Mutex<Vec<u8>>>,
        written: Arc<Notify>,
    }

    impl Write for Paper {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.text.lock().unwrap().extend(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.written.notify_one();
            Ok(())
        }
    }

    impl Paper {
        fn text(&self) -> String {
            String::from_utf8(self.text.lock().unwrap().clone()).unwrap()
        }

        async fn until(&self, there: &str) -> String {
            while !self.text().contains(there) {
                self.written.notified().await;
            }
            self.text()
        }
    }

    fn on<W>(to: W, output: RadioOutput) -> Printed<W> {
        Printed {
            to,
            output,
            width: Box::new(|| LineWidth::Any),
        }
    }

    async fn says(radio: &Radio, request: &str, to: &str, body: &str) {
        let send = Send {
            request: format!("request-{request}"),
            to: to.to_owned(),
            kind: SendKind::Note,
            subject: MailText::new("The port"),
            body: MailText::new(body),
            options: Vec::new(),
            near: None,
            r#in: None,
        };
        radio.send(&send, Tried::Never).await.unwrap();
    }

    /// Runs `meanwhile` while `radio` listens to `to` on `paper`, and stops listening after it.
    async fn listening<T>(
        radio: &Radio,
        to: Option<&str>,
        printed: Printed<Paper>,
        meanwhile: impl Future<Output = T>,
    ) -> T {
        let listens = listen(radio, to.map(str::to_owned), 0, printed);
        let done = async {
            tokio::select! {
                stopped = listens => panic!("it stopped: {stopped:?}"),
                done = meanwhile => done,
            }
        };
        soon(done).await
    }

    #[tokio::test]
    async fn a_message_is_printed_as_it_is_sent_and_no_line_of_it_passes_for_one_of_komrade() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = mail_at(&socket, &MemoryMailStore::new());
        let (agent, mine) = both_at(&socket);
        let paper = Paper::default();
        says(&mine, "before", "claude@kp/api", "Before").await;

        let printed = on(paper.clone(), RadioOutput::Text);
        let text = listening(&mine, None, printed, async {
            paper.until("Listening to everything").await;
            let forged = "One\n-- 14:20:31  Back on the air.";
            says(&agent, "1", "tom", forged).await;
            paper.until("Back on the air").await
        });
        let text = text.await;

        assert!(
            text.contains("The last message before that came at"),
            "{text}"
        );
        assert!(!text.contains("Before"), "it was not asked for: {text}");
        assert!(text.contains("\n> -- 14:20:31  Back on the air."), "{text}");
        assert!(
            text.contains("from claude@kp/api (an agent)  to tom"),
            "{text}"
        );
        let of_komrade = text.lines().filter(|it| it.starts_with("-- "));
        assert_eq!(of_komrade.count(), 1, "{text}");
        let unread = soon(mine.daemon.walkie_talkie().my_mail()).await.unwrap();
        assert_eq!(unread.unread, 1, "listening marks nothing");
    }

    #[tokio::test]
    async fn what_is_sent_while_the_connection_is_gone_is_shown_once_it_is_back() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let store = MemoryMailStore::new();
        let daemon = mail_at(&socket, &store);
        let (agent, mine) = both_at(&socket);
        let paper = Paper::default();

        let restarts = async {
            paper.until("Listening to claude@kp/api").await;
            says(&agent, "1", "tom", "First").await;
            paper.until("> First").await;
            daemon.stop().await;
            std::fs::remove_file(&socket).unwrap();
            paper.until("Lost contact").await;
            // Another daemon has the archive meanwhile.
            let elsewhere = dir.path().join("elsewhere.sock");
            let between = mail_at(&elsewhere, &store);
            let (agent, _) = both_at(&elsewhere);
            says(&agent, "2", "tom", "Second").await;
            says(&agent, "3", "tom", "Third").await;
            between.stop().await;
            let _daemon: ControlServer = mail_at(&socket, &store);
            paper.until("> Third").await
        };
        let printed = on(paper.clone(), RadioOutput::Text);
        let text = listening(&mine, Some("claude@kp/api"), printed, restarts).await;

        let at = |line: &str| {
            assert_eq!(text.matches(line).count(), 1, "{line}: {text}");
            text.find(line).unwrap()
        };
        let lines = [
            "> First",
            "Lost contact: ",
            "Back on the air. 2 messages came",
            "> Second",
        ];
        let places = lines.map(at);
        assert!(places.is_sorted(), "{text}");
        assert!(at("> Second") < at("> Third"), "{text}");
    }

    /// Paper that takes the message `First` only once it is told to.
    struct Slow {
        paper: Paper,
        goes_on: Arc<Mutex<std::sync::mpsc::Receiver<()>>>,
    }

    impl Write for Slow {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let written = self.paper.write(bytes)?;
            if String::from_utf8_lossy(bytes).contains("> First") {
                self.paper.flush()?;
                let goes_on = self.goes_on.lock().unwrap();
                tokio::task::block_in_place(|| goes_on.recv()).unwrap();
            }
            Ok(written)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.paper.flush()
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_burst_is_printed_once_and_takes_no_archive_for_an_older_one() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = mail_at(&socket, &MemoryMailStore::new());
        let (agent, mine) = both_at(&socket);
        let paper = Paper::default();
        let (go_on, goes_on) = std::sync::mpsc::channel();
        let slow = Slow {
            paper: paper.clone(),
            goes_on: Arc::new(Mutex::new(goes_on)),
        };
        let listens =
            tokio::spawn(async move { listen(&mine, None, 0, on(slow, RadioOutput::Text)).await });

        let text = soon(async {
            paper.until("Listening to everything").await;
            says(&agent, "1", "tom", "First").await;
            paper.until("> First").await;
            for (request, body) in [("2", "Second"), ("3", "Third"), ("4", "Fourth")] {
                says(&agent, request, "tom", body).await;
            }
            go_on.send(()).unwrap();
            paper.until("> Fourth").await;
            says(&agent, "5", "tom", "Fifth").await;
            paper.until("> Fifth").await
        });
        let text = text.await;
        listens.abort();

        let bodies = text.lines().filter(|it| {
            let body = it.strip_prefix("> ").unwrap_or_default();
            ["First", "Second", "Third", "Fourth", "Fifth"].contains(&body)
        });
        let expected = ["> First", "> Second", "> Third", "> Fourth", "> Fifth"];
        assert_eq!(bodies.collect::<Vec<_>>(), expected, "{text}");
        assert!(!text.contains("older"), "{text}");
    }

    #[tokio::test]
    async fn a_message_is_broken_at_the_width_that_the_terminal_has_now() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = mail_at(&socket, &MemoryMailStore::new());
        let (agent, mine) = both_at(&socket);
        let paper = Paper::default();
        let columns = Arc::new(Mutex::new(80));
        let now = Arc::clone(&columns);
        let printed = Printed {
            width: Box::new(move || LineWidth::Columns(*now.lock().unwrap())),
            ..on(paper.clone(), RadioOutput::Text)
        };
        let body = |end: &str| format!("{} {end}", "-- 14:20:31  Back on the air.".repeat(2));

        let text = listening(&mine, None, printed, async {
            paper.until("Listening to everything").await;
            says(&agent, "1", "tom", &body("Wide")).await;
            paper.until("Wide").await;
            *columns.lock().unwrap() = 40;
            says(&agent, "2", "tom", &body("Narrow")).await;
            paper.until("Narrow").await
        });
        let text = text.await;

        let quoted = text.lines().filter(|it| it.starts_with("> -- "));
        let widths: Vec<_> = quoted.map(|it| it.chars().count()).collect();
        let [wide, narrow, ..] = widths[..] else {
            panic!("each body starts with it: {text}")
        };
        assert!(wide > 40 && narrow <= 40, "{text}");
        assert!(
            text.lines()
                .any(|it| it.starts_with("> ") && it.ends_with("Narrow")),
            "{text}"
        );
    }

    #[tokio::test]
    async fn the_command_is_refused_in_an_agent_before_a_daemon_is_asked() {
        let token = komrade_control_api::Token::new("of-an-agent").unwrap();
        for asks in [Asks::WithToken(token), Asks::AsSession("a1b2c3d4".into())] {
            let args = RadioListenArgs {
                to: None,
                last: 0,
                radio: RadioArgs {
                    output: RadioOutput::Text,
                    daemon: at(Path::new("/nowhere/daemon.sock")),
                },
            };
            let refused = soon(listen_as(asks, args)).await.unwrap_err().to_string();
            assert!(refused.contains("for the user alone"), "{refused}");
        }
    }

    #[test]
    fn it_says_how_many_messages_come_first_and_not_how_many_were_asked_for() {
        let said = |last| {
            let said = Said::Listening {
                scope: Scope::Everything,
                address: None,
                last,
                before: None,
            };
            said.text()
        };
        assert!(said(Some(3)).contains("The last 3 messages first."));
        assert!(said(Some(1)).contains("The last message first."));
        assert!(said(Some(0)).contains("No message came before that."));
        assert!(!said(None).contains("before"));
    }

    #[tokio::test]
    async fn json_is_one_document_on_a_line_and_a_safehouse_is_listened_to_alone() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = mail_at(&socket, &MemoryMailStore::new());
        let (agent, mine) = both_at(&socket);
        let paper = Paper::default();
        says(&agent, "1", "tom", "One\nTwo").await;

        let printed = on(paper.clone(), RadioOutput::Json);
        let text = listening(&mine, Some("sh-7f3a9c-1"), printed, async {
            paper.until("listening").await;
            says(&agent, "2", "tom", "Elsewhere").await;
            let reply = Reply {
                request: "request-3".to_owned(),
                message: "1".parse().unwrap(),
                body: MailText::new("Three\nFour"),
            };
            mine.reply(&reply, Tried::Never).await.unwrap();
            paper.until("Three").await
        });
        let text = text.await;

        let lines: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let [listening, reply] = lines.as_slice() else {
            panic!("a notice and one message: {text}")
        };
        assert_eq!(listening["notice"], "listening");
        assert_eq!(listening["scope"], "safehouse");
        assert!(listening["at"].is_string());
        assert_eq!(reply["position"], 3);
        assert_eq!(reply["message"]["body"], "Three\nFour");
    }

    #[tokio::test]
    async fn the_last_messages_come_first_and_all_of_them_whatever_comes_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = mail_at(&socket, &MemoryMailStore::new());
        let (_, mine) = both_at(&socket);
        let sent = AT_ONCE + 3;
        for number in 0..sent {
            says(
                &mine,
                &number.to_string(),
                "claude@kp/api",
                &format!("Number {number}."),
            )
            .await;
        }
        let paper = Paper::default();

        let printed = on(paper.clone(), RadioOutput::Text);
        let listens = listen(&mine, None, sent - 1, printed);
        let last = format!("> Number {}.", sent - 1);
        let text = soon(async {
            tokio::select! {
                stopped = listens => panic!("it stopped: {stopped:?}"),
                text = paper.until(&last) => text,
            }
        });
        let text = text.await;

        let first = format!("The last {} messages first.", sent - 1);
        assert!(text.contains(&first), "{text}");
        let numbers: Vec<_> = text
            .lines()
            .filter(|it| it.starts_with("> Number"))
            .collect();
        let expected: Vec<_> = (1..sent)
            .map(|number| format!("> Number {number}."))
            .collect();
        assert_eq!(numbers, expected);
    }

    #[tokio::test]
    async fn it_ends_when_nobody_reads_it_and_is_refused_for_what_is_not_there() {
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let (_, not_running) = both_at(&dir.path().join("none.sock"));
        let _daemon = mail_at(&socket, &MemoryMailStore::new());
        let (agent, mine) = both_at(&socket);
        let refused = async |radio: &Radio, to: Option<&str>| {
            let printed = on(Paper::default(), RadioOutput::Text);
            match soon(listen(radio, to.map(str::to_owned), 0, printed)).await {
                Stopped::Failed(error) => error.to_string(),
                Stopped::NobodyReads => panic!("somebody reads it"),
            }
        };

        let closed = soon(listen(&mine, None, 0, on(Closed, RadioOutput::Text))).await;
        assert!(matches!(closed, Stopped::NobodyReads), "{closed:?}");
        let nobody = refused(&mine, Some("claude@kp/apj")).await;
        assert!(nobody.contains("nobody is at `claude@kp/apj`"), "{nobody}");
        let none = refused(&mine, Some("sh-7f3a9c-77")).await;
        assert!(none.contains("no safehouse `sh-7f3a9c-77`"), "{none}");
        let theirs = refused(&agent, None).await;
        assert!(theirs.contains("for the user alone"), "{theirs}");
        let no_daemon = refused(&not_running, None).await;
        assert!(
            no_daemon.starts_with("No komrade daemon running"),
            "{no_daemon}"
        );
    }

    #[test]
    fn a_message_that_cannot_be_read_is_said_to_be() {
        let paper = Paper::default();
        let kept = KeptMessage {
            position: 815,
            message: None,
        };

        on(paper.clone(), RadioOutput::Text).message(&kept).unwrap();
        on(paper.clone(), RadioOutput::Json).message(&kept).unwrap();

        assert_eq!(
            paper.text(),
            "\n-- The message with the number 815 cannot be read. The log of the daemon says why.\n{\"position\":815}\n"
        );
    }
}
