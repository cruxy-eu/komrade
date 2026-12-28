//! `komrade radio`: mail between the sessions and me.
//!
//! What I read is in the theme of the Walkie Talkie, and what an agent reads is plain. The facts come first in both.

use std::collections::BTreeSet;
use std::io::{IsTerminal, Read as _};
use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, ValueEnum};
use komrade_agents::{LineWidth, MailToRead, MailWriter, mail_text};
use komrade_control_client::SendError as Unsent;
use komrade_machine::prelude::*;
use komrade_walkie_talkie_client::{
    Address, Check, Checked, Kind, ListSafehouses, ListedSafehouse, ListedSafehouses,
    MailReference, MailText, Message, Only, Reaches, Read, SafehouseId, Send, Sent, Then,
    Timestamp, WorkspaceAddress, Writer,
};
use serde::Serialize;

use crate::cmd::CmdError;
use crate::cmd::asking::{Asks, as_who_asks, not_reached_by_an_agent};
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::sessions::here;
use crate::cmd::workspace_list::{Named, named};
use crate::fmt::table::Table;

/// How much text one `check` prints. Claude Code keeps about 30,000 characters of what a command prints.
const CHARACTERS: usize = 24_000;

/// How many safehouses `list` prints.
const MOST_LISTED: usize = 50;

/// How often a request is sent while no answer comes. The daemon carries it out once.
const TRIES: usize = 3;

/// How long a daemon that broke off has to come back before the next try.
const BETWEEN_TRIES: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RadioOutput {
    Text,
    /// The answer of the daemon, as one document
    Json,
}

/// What everything of `komrade radio` takes.
#[derive(Args)]
pub struct RadioArgs {
    /// Output format
    #[arg(short, long, value_enum, default_value = "text")]
    pub output: RadioOutput,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade radio send`.
#[derive(Args)]
pub struct RadioSendArgs {
    /// Who gets it: a session, as `claude@kp/0.19/api`, or `claude@api` for one near you, or the name of the user
    #[arg(long)]
    pub to: String,

    /// What it is about, in one line
    #[arg(long)]
    pub subject: String,

    /// What else there is to say
    #[arg(long, conflicts_with = "body_file")]
    pub body: Option<String>,

    /// The file that holds the body, or `-` for the standard input
    #[arg(long)]
    pub body_file: Option<PathBuf>,

    /// What it wants of its reader
    #[arg(long = "type", value_enum, default_value = "note")]
    pub kind: SentKind,

    /// The answers that a question gives to choose from, as `release/0.19,main`
    #[arg(long, value_delimiter = ',')]
    pub options: Vec<String>,

    /// The safehouse that it goes on in, as `sh-7f3a9c-813`. A new one when it is left out
    #[arg(long = "in")]
    pub within: Option<SafehouseId>,

    /// The ID that an earlier try printed, so that the message is not sent twice
    #[arg(long)]
    pub request: Option<String>,

    #[command(flatten)]
    pub radio: RadioArgs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SentKind {
    /// It is there to be read
    Note,
    /// It waits for an answer
    Question,
    /// Work stands still until somebody acts
    Escalation,
}

/// Arguments for `komrade radio check`.
#[derive(Args)]
pub struct RadioCheckArgs {
    /// Leave the messages unread
    #[arg(long)]
    pub peek: bool,

    /// The ID that an earlier try printed, which has the same messages again
    #[arg(long)]
    pub request: Option<String>,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Arguments for `komrade radio list`.
#[derive(Args)]
pub struct RadioListArgs {
    /// Those of this address instead of your own, which the user alone may see
    #[arg(long)]
    pub address: Option<String>,

    /// Those with something unread
    #[arg(long)]
    pub unread: bool,

    /// Those in which somebody waits for an answer or an action
    #[arg(long)]
    pub waits_for_me: bool,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Arguments for `komrade radio show`.
#[derive(Args)]
pub struct RadioShowArgs {
    /// The safehouse, as `sh-7f3a9c-813`, or a message in it, as `msg-7f3a9c-815` or `815`
    pub safehouse: MailReference,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Who reads what a command prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reader {
    Me,
    Agent,
}

/// The daemon, and who asks it.
struct Radio {
    daemon: ControlPlane,
    reader: Reader,
}

impl Radio {
    async fn tuned(args: SocketArgs, asks: Asks) -> Result<Self, CmdError> {
        let reader = match asks {
            Asks::Me => Reader::Me,
            Asks::WithToken(_) | Asks::AsSession(_) => Reader::Agent,
        };
        let daemon = as_who_asks(args, asks).await?;
        Ok(Self { daemon, reader })
    }

    /// The workspace of the directory I am in, which my short addresses start from. The daemon knows that of a session.
    async fn near(&self) -> Option<WorkspaceAddress> {
        if self.reader == Reader::Agent {
            return None;
        }
        // In no workspace, a short address is the one that a single workspace has.
        let (here, tree) = (here().ok()?, self.daemon.tree().await.ok()?);
        match named(&tree, ".", &here).ok()? {
            Named::Exactly(workspace) | Named::Loosely(workspace) => Some(workspace),
        }
    }

    /// Why the daemon gave no answer of its own to a request that changes nothing.
    fn unread(&self, error: &Unsent) -> CmdError {
        match (error, self.reader) {
            (Unsent::Unreachable, Reader::Agent) => not_reached_by_an_agent(&self.daemon),
            _ => self.daemon.unread_answer(error),
        }
    }

    async fn send(&self, send: &Send) -> Result<Sent, CmdError> {
        let client = self.daemon.walkie_talkie();
        let sent = until_answered(BETWEEN_TRIES, || client.send(send)).await;
        let sent = sent.map_err(|untold| match untold {
            Untold::NotAsked(Unsent::Unreachable) => match self.reader {
                Reader::Me => CmdError::failed("Nothing was sent: the daemon does not run."),
                Reader::Agent => CmdError::failed(format!(
                    "Nothing was sent. {}",
                    not_reached_by_an_agent(&self.daemon)
                )),
            },
            Untold::NotAsked(error) => self.daemon.unsent(&error),
            Untold::MayBeDone => CmdError::failed(format!(
                "The daemon gave no answer. It may have been sent. Run it again with --request {}, which sends it once.",
                send.request
            )),
        })?;
        sent.map_err(|refused| CmdError::failed(format!("Nothing was sent: {refused}.")).into())
    }

    async fn check(&self, check: &Check) -> Result<Checked, CmdError> {
        let client = self.daemon.walkie_talkie();
        let checked = until_answered(BETWEEN_TRIES, || client.check(check)).await;
        let checked = checked.map_err(|untold| match untold {
            Untold::NotAsked(error) => self.unread(&error),
            Untold::MayBeDone => CmdError::failed(format!(
                "The daemon gave no answer, and messages may count as read. Run it again with --request {}, which has \
                 them again.",
                check.request
            )),
        })?;
        checked.map_err(|refused| CmdError::failed(format!("No mail came: {refused}.")).into())
    }

    async fn list(&self, args: &RadioListArgs) -> Result<ListedSafehouses, CmdError> {
        let near = match &args.address {
            Some(_) => self.near().await,
            None => None,
        };
        let only = [
            (args.unread, Only::Unread),
            (args.waits_for_me, Only::WaitsForMe),
        ];
        let only = only.into_iter().filter(|(asked, _)| *asked);
        let list = ListSafehouses {
            of: args.address.clone(),
            near,
            only: only.map(|(_, only)| only).collect::<BTreeSet<_>>(),
            most: MOST_LISTED,
        };
        let listed = self.daemon.walkie_talkie().safehouses(&list).await;
        let listed = listed.map_err(|error| self.unread(&error))?;
        listed.map_err(|refused| CmdError::failed(format!("Nothing is listed: {refused}.")).into())
    }
}

/// Why no answer came.
#[derive(Debug, PartialEq, Eq)]
enum Untold {
    /// The daemon did nothing.
    NotAsked(Unsent),
    MayBeDone,
}

/// Asks `ask` until the daemon answers, [`TRIES`] times at most, with `pause` between two tries.
async fn until_answered<T, F>(
    pause: Duration,
    ask: impl Fn() -> F,
) -> std::result::Result<T, Untold>
where
    F: Future<Output = std::result::Result<T, Unsent>>,
{
    let mut tried = 0;
    loop {
        tried += 1;
        match ask().await {
            Ok(answer) => return Ok(answer),
            Err(Unsent::Unanswered { .. }) => {}
            // An earlier try may have been heard, and the daemon stopped since.
            Err(Unsent::Unreachable | Unsent::Unavailable { .. }) if tried > 1 => {}
            Err(_) if tried > 1 => return Err(Untold::MayBeDone),
            Err(error) => return Err(Untold::NotAsked(error)),
        }
        if tried == TRIES {
            return Err(Untold::MayBeDone);
        }
        tokio::time::sleep(pause).await;
    }
}

/// What a request is called, so that asking it again does nothing twice.
fn request_id() -> String {
    const CHARACTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let drawn = (0..8).map(|_| char::from(CHARACTERS[rand::random_range(0..CHARACTERS.len())]));
    format!("r-{}", drawn.collect::<String>())
}

/// Send a message.
pub async fn radio_send(args: RadioSendArgs) -> Result<(), CmdError> {
    let body = body(args.body, args.body_file)?;
    let radio = Radio::tuned(args.radio.daemon, Asks::from_env()?).await?;
    let send = Send {
        request: args.request.unwrap_or_else(request_id),
        near: radio.near().await,
        to: args.to,
        kind: match args.kind {
            SentKind::Note => Kind::Note,
            SentKind::Question => Kind::Question,
            SentKind::Escalation => Kind::Escalation,
        },
        subject: MailText::new(args.subject),
        body: MailText::new(body),
        options: args.options.into_iter().map(MailText::new).collect(),
        r#in: args.within,
    };
    let sent = radio.send(&send).await?;
    print(args.radio.output, &sent, || sent_line(&sent))
}

/// Print the unread mail, and mark it read.
pub async fn radio_check(args: RadioCheckArgs) -> Result<(), CmdError> {
    let radio = Radio::tuned(args.radio.daemon, Asks::from_env()?).await?;
    let check = Check {
        request: args.request.unwrap_or_else(request_id),
        then: if args.peek {
            Then::LeaveUnread
        } else {
            Then::MarkRead
        },
        characters: CHARACTERS,
    };
    let checked = radio.check(&check).await?;
    print(args.radio.output, &checked, || {
        checked_text(&checked, radio.reader, line_width())
    })
}

/// List safehouses, and mark nothing.
pub async fn radio_list(args: RadioListArgs) -> Result<(), CmdError> {
    let radio = Radio::tuned(args.radio.daemon.clone(), Asks::from_env()?).await?;
    let listed = radio.list(&args).await?;
    if args.radio.output == RadioOutput::Text && !listed.safehouses.is_empty() {
        table(&listed, chrono::Utc::now()).print();
        if listed.more {
            eprintln!("There are more than these {MOST_LISTED}.");
        }
        return Ok(());
    }
    print(args.radio.output, &listed, || {
        format!("No safehouse of {} to list.", listed.of)
    })
}

/// Print one safehouse, and mark nothing.
pub async fn radio_show(args: RadioShowArgs) -> Result<(), CmdError> {
    let radio = Radio::tuned(args.radio.daemon, Asks::from_env()?).await?;
    let read = Read { of: args.safehouse };
    let read = radio.daemon.walkie_talkie().read(&read).await;
    let read = read
        .map_err(|error| radio.unread(&error))?
        .map_err(|refused| CmdError::failed(format!("Nothing is shown: {refused}.")))?;
    print(args.radio.output, &read, || {
        let heading = format!("{} in {}.", messages(read.messages.len()), read.id);
        mail_text(&heading, &to_read(&read.messages), line_width())
    })
}

fn print<T: Serialize>(
    output: RadioOutput,
    answer: &T,
    text: impl FnOnce() -> String,
) -> Result<(), CmdError> {
    let printed = match output {
        RadioOutput::Text => text(),
        RadioOutput::Json => serde_json::to_string_pretty(answer)
            .or_raise(|| CmdError::failed("Failed to print the answer"))?,
    };
    println!("{printed}");
    Ok(())
}

fn body(text: Option<String>, file: Option<PathBuf>) -> Result<String, CmdError> {
    let Some(file) = file else {
        return Ok(text.unwrap_or_default());
    };
    let read = if file.as_os_str() == "-" {
        let mut text = String::new();
        let read = std::io::stdin().read_to_string(&mut text);
        read.map(|_| text)
    } else {
        std::fs::read_to_string(&file)
    };
    read.map_err(|error| {
        let file = file.display();
        CmdError::failed(format!(
            "Nothing was sent: the body cannot be read from `{file}`: {error}"
        ))
        .into()
    })
}

/// The facts first, and the theme only closes them: an agent reads this line too.
fn sent_line(sent: &Sent) -> String {
    let Sent {
        id, to, reaches, ..
    } = sent;
    match reaches {
        Reaches::Me => format!("Sent to {to}: {id}. Over."),
        Reaches::Session { .. } => {
            format!("Sent to {to}: {id}, which is read when that session checks its mail. Over.")
        }
        Reaches::NobodyYet => {
            format!("Sent to {to}: {id}. Nobody works there yet, so it waits. Over.")
        }
    }
}

fn messages(count: usize) -> String {
    match count {
        1 => "1 message".to_owned(),
        count => format!("{count} messages"),
    }
}

fn checked_text(checked: &Checked, reader: Reader, width: LineWidth) -> String {
    let address = &checked.address;
    let mut notes = Vec::new();
    if !checked.unreadable.is_empty() {
        let ids: Vec<_> = checked.unreadable.iter().map(ToString::to_string).collect();
        notes.push(format!(
            "The daemon cannot read {}, which stay unread. Its log says why.",
            ids.join(", ")
        ));
    }
    if let Some(not_marked) = &checked.not_marked {
        notes.push(format!(
            "These messages stay unread, and come again: {}.",
            not_marked.reason
        ));
    }
    if checked.left > 0 {
        notes.push(format!(
            "{} more unread: the next `komrade radio check` has them.",
            checked.left
        ));
    }
    let has_none = checked.messages.is_empty();
    let text = match reader {
        // It is silent only when nothing at all is unread.
        Reader::Me if has_none && notes.is_empty() => {
            return format!("Radio silence. No unread mail for {address}.");
        }
        _ if has_none && notes.is_empty() => return format!("No unread mail for {address}."),
        _ => {
            let heading = format!("{} for {address}.", messages(checked.messages.len()));
            mail_text(&heading, &to_read(&checked.messages), width)
        }
    };
    if notes.is_empty() {
        return text;
    }
    format!("{text}\n\n{}", notes.join("\n"))
}

fn to_read(messages: &[Message]) -> Vec<MailToRead<'_>> {
    let to_read = messages.iter().map(|message| MailToRead {
        id: message.id.to_string(),
        safehouse: message.safehouse.to_string(),
        kind: message.kind.to_string(),
        in_reply_to: message.in_reply_to.as_ref().map(ToString::to_string),
        from: message.from.to_string(),
        by: match message.written_by {
            Writer::Agent => MailWriter::Agent,
            Writer::User => MailWriter::User,
        },
        to: message.to.to_string(),
        sent_at: message
            .sent_at
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        subject: message.subject.as_str(),
        body: message.body.as_str(),
        options: message.options.iter().map(MailText::as_str).collect(),
        cut_of: message.cut.map(|cut| cut.of),
    });
    to_read.collect()
}

/// As wide as the terminal that reads the lines, when one does.
fn line_width() -> LineWidth {
    if !std::io::stdout().is_terminal() {
        return LineWidth::Any;
    }
    match ratatui::crossterm::terminal::size() {
        Ok((columns, _)) => LineWidth::Columns(columns.into()),
        Err(_) => LineWidth::Any,
    }
}

fn table(listed: &ListedSafehouses, now: Timestamp) -> Table {
    let headers = vec!["SAFEHOUSE", "WAITS", "WITH", "LAST", "SUBJECT"];
    listed
        .safehouses
        .iter()
        .fold(Table::new().headers(headers), |table, safehouse| {
            table.row(vec![
                safehouse.id.to_string(),
                waits(safehouse),
                with(safehouse, &listed.of),
                ago(now - safehouse.last_at),
                safehouse.subject.as_str().to_owned(),
            ])
        })
}

fn waits(safehouse: &ListedSafehouse) -> String {
    let question = safehouse.open_question.is_some();
    match (question, safehouse.unread) {
        (true, _) => "question".to_owned(),
        (false, 0) => "-".to_owned(),
        (false, unread) => format!("{unread} unread"),
    }
}

/// Everybody in it but the one whose list it is.
fn with(safehouse: &ListedSafehouse, own: &Address) -> String {
    let others = safehouse.with.iter().filter(|it| *it != own);
    let others: Vec<_> = others.map(ToString::to_string).collect();
    others.join(", ")
}

fn ago(since: chrono::TimeDelta) -> String {
    match since.num_minutes() {
        ..1 => "now".to_owned(),
        minutes @ 1..60 => format!("{minutes}m ago"),
        minutes @ 60..1440 => format!("{}h ago", minutes / 60),
        minutes => format!("{}d ago", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use komrade_sessions_client::Place;
    use komrade_walkie_talkie_client::{ListError, NotMarked, SendError};

    use super::*;
    use crate::cmd::local_daemon::tests::{OlderDaemon, at, soon};
    use crate::cmd::scripted_daemon::{Mail, Scripted, ScriptedDaemon, session_in};

    const MAIN: &str = "login@kp/main";

    fn text(text: &str) -> MailText {
        MailText::new(text)
    }

    fn message() -> Message {
        Message {
            id: "msg-7f3a9c-813".parse().unwrap(),
            safehouse: "sh-7f3a9c-813".parse().unwrap(),
            kind: Kind::Note,
            from: "claude@kp/api".parse().unwrap(),
            written_by: Writer::Agent,
            to: MAIN.parse().unwrap(),
            in_reply_to: None,
            subject: text("The port is 7001"),
            body: MailText::default(),
            options: vec![],
            sent_at: Timestamp::UNIX_EPOCH,
            cut: None,
        }
    }

    fn checked(messages: Vec<Message>) -> Checked {
        Checked {
            address: MAIN.parse().unwrap(),
            messages,
            unreadable: vec![],
            left: 0,
            not_marked: None,
        }
    }

    fn sent(to: &str, reaches: Reaches) -> Sent {
        Sent {
            id: "msg-7f3a9c-813".parse().unwrap(),
            safehouse: "sh-7f3a9c-813".parse().unwrap(),
            to: to.parse().unwrap(),
            reaches,
        }
    }

    fn note() -> Send {
        Send {
            request: "r-8f2k1q9z".to_owned(),
            to: "claude@api".to_owned(),
            kind: Kind::Note,
            subject: text("The port is 7001"),
            body: MailText::default(),
            options: vec![],
            near: None,
            r#in: None,
        }
    }

    fn check() -> Check {
        Check {
            request: "r-0d4f7b12".to_owned(),
            then: Then::MarkRead,
            characters: CHARACTERS,
        }
    }

    fn daemon(mail: Mail) -> ScriptedDaemon {
        let workspace = "kp/main".parse().unwrap();
        ScriptedDaemon::with(Scripted {
            session: session_in(Place::Workspace { workspace }),
            mail: Some(mail),
            ..Scripted::default()
        })
    }

    async fn tuned(daemon: &ScriptedDaemon, asks: Asks) -> Radio {
        soon(Radio::tuned(daemon.socket(), asks)).await.unwrap()
    }

    fn as_session() -> Asks {
        Asks::AsSession("a1b2c3d4".into())
    }

    #[test]
    fn a_sent_message_says_who_reads_it() {
        let session = Reaches::Session {
            session: "claude@kp/api".parse().unwrap(),
        };

        assert_eq!(
            sent_line(&sent("claude@kp/api", session)),
            "Sent to claude@kp/api: msg-7f3a9c-813, which is read when that session checks its mail. Over."
        );
        assert_eq!(
            sent_line(&sent("tom", Reaches::Me)),
            "Sent to tom: msg-7f3a9c-813. Over."
        );
        assert_eq!(
            sent_line(&sent("kp/docs", Reaches::NobodyYet)),
            "Sent to kp/docs: msg-7f3a9c-813. Nobody works there yet, so it waits. Over."
        );
    }

    #[test]
    fn silence_is_said_to_me_in_the_theme_and_to_an_agent_plainly() {
        let none = checked(vec![]);

        assert_eq!(
            checked_text(&none, Reader::Me, LineWidth::Any),
            "Radio silence. No unread mail for login@kp/main."
        );
        assert_eq!(
            checked_text(&none, Reader::Agent, LineWidth::Any),
            "No unread mail for login@kp/main."
        );
    }

    #[test]
    fn mail_that_did_not_come_whole_is_never_silence() {
        let torn = Checked {
            unreadable: vec!["msg-7f3a9c-812".parse().unwrap()],
            ..checked(vec![])
        };
        let more = Checked {
            left: 3,
            not_marked: Some(NotMarked {
                reason: "the disk is full".to_owned(),
            }),
            ..checked(vec![message()])
        };

        let torn = checked_text(&torn, Reader::Me, LineWidth::Any);
        assert!(!torn.contains("silence"), "{torn}");
        assert!(torn.contains("cannot read msg-7f3a9c-812"), "{torn}");
        let more = checked_text(&more, Reader::Agent, LineWidth::Any);
        assert!(more.starts_with("1 message for login@kp/main."), "{more}");
        assert!(more.contains("\n> The port is 7001\n"), "{more}");
        assert!(more.contains("come again: the disk is full."), "{more}");
        assert!(more.contains("3 more unread"), "{more}");
    }

    #[test]
    fn a_list_says_what_waits_and_who_else_is_in_it() {
        let safehouse = |open_question: Option<&str>, unread, minutes| ListedSafehouse {
            id: "sh-7f3a9c-813".parse().unwrap(),
            subject: text("Which base?"),
            with: vec!["claude@kp/api".parse().unwrap(), "tom".parse().unwrap()],
            messages: 1,
            unread,
            open_question: open_question.map(|it| it.parse().unwrap()),
            last_at: Timestamp::UNIX_EPOCH - chrono::TimeDelta::minutes(minutes),
        };
        let listed = ListedSafehouses {
            of: "tom".parse().unwrap(),
            safehouses: vec![
                safehouse(Some("msg-7f3a9c-813"), 1, 2),
                safehouse(None, 2, 180),
                safehouse(None, 0, 3000),
            ],
            more: false,
        };

        let table = table(&listed, Timestamp::UNIX_EPOCH);

        let row = |waits: &str, last: &str| {
            let row = ["sh-7f3a9c-813", waits, "claude@kp/api", last, "Which base?"];
            row.map(str::to_owned).to_vec()
        };
        assert_eq!(
            table.rows,
            [
                row("question", "2m ago"),
                row("2 unread", "3h ago"),
                row("-", "2d ago")
            ]
        );
    }

    #[tokio::test]
    async fn no_answer_is_asked_for_again_and_never_taken_for_nothing_done() {
        let unanswered = || Unsent::Unanswered {
            feature: "walkie-talkie",
            operation: "send",
        };
        let asked = async |answers: Vec<std::result::Result<u8, Unsent>>| {
            let answers = RefCell::new(answers.into_iter());
            let told = until_answered(Duration::ZERO, || {
                let answer = answers.borrow_mut().next().expect("no more tries");
                async { answer }
            });
            let told = told.await;
            (told, answers.borrow().len())
        };

        let later = asked(vec![Err(unanswered()), Err(Unsent::Unreachable), Ok(7)]).await;
        assert_eq!(later, (Ok(7), 0));
        let never = asked(vec![
            Err(unanswered()),
            Err(Unsent::Unreachable),
            Err(unanswered()),
        ]);
        assert_eq!(never.await, (Err(Untold::MayBeDone), 0));
        let not_there = asked(vec![Err(Unsent::Unreachable), Ok(7)]).await;
        let not_asked = Err(Untold::NotAsked(Unsent::Unreachable));
        assert_eq!(not_there, (not_asked, 1), "nothing was asked of it");
    }

    #[tokio::test]
    async fn a_message_goes_out_as_whoever_asks_and_a_refusal_says_that_nothing_was_sent() {
        let refused = SendError::UnknownAddress {
            address: "claude@apy".to_owned(),
            nearest: vec!["claude@kp/api".parse().unwrap()],
        };
        let served = daemon(Mail {
            sent: Ok(sent("tom", Reaches::Me)),
            ..Mail::default()
        });
        let refusing = daemon(Mail {
            sent: Err(refused),
            ..Mail::default()
        });

        for asks in [as_session(), Asks::Me] {
            soon(tuned(&served, asks).await.send(&note()))
                .await
                .unwrap();
        }
        let refused = soon(tuned(&refusing, Asks::Me).await.send(&note())).await;

        let asked = served.asked();
        assert!(asked[0].starts_with("login@kp/main: {"), "{asked:?}");
        assert!(asked[0].contains(r#""request":"r-8f2k1q9z""#), "{asked:?}");
        assert!(asked[1].starts_with("me: {"), "{asked:?}");
        assert_eq!(
            refused.unwrap_err().to_string(),
            "Nothing was sent: mail cannot be sent to `claude@apy`. There is: `claude@kp/api`."
        );
    }

    #[tokio::test]
    async fn the_mail_of_a_check_comes_as_the_daemon_hands_it_over() {
        let served = daemon(Mail {
            checked: Ok(checked(vec![message()])),
            listed: Err(ListError::NotYours {
                address: "tom".parse().unwrap(),
            }),
            ..Mail::default()
        });
        let radio = tuned(&served, as_session()).await;

        let came = soon(radio.check(&check())).await.unwrap();
        let refused = soon(radio.list(&RadioListArgs {
            address: Some("tom".to_owned()),
            unread: true,
            waits_for_me: false,
            radio: RadioArgs {
                output: RadioOutput::Text,
                daemon: SocketArgs::default(),
            },
        }))
        .await;

        assert_eq!(came, checked(vec![message()]));
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains("for the user alone"), "{refused}");
        let list = served.asked().pop().unwrap();
        assert!(list.contains(r#""only":["unread"]"#), "{list}");
    }

    #[tokio::test]
    async fn a_daemon_that_does_not_run_or_is_older_sent_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let radio = |reader| Radio {
            daemon: ControlPlane::at(at(&socket)).unwrap(),
            reader,
        };

        let mine = soon(radio(Reader::Me).send(&note())).await;
        let of_agent = soon(radio(Reader::Agent).send(&note())).await;
        let checked = soon(radio(Reader::Agent).check(&check())).await;
        let _server = OlderDaemon::default().listen(&socket);
        let older = soon(radio(Reader::Me).send(&note())).await;

        assert_eq!(
            mine.unwrap_err().to_string(),
            "Nothing was sent: the daemon does not run."
        );
        for said in [of_agent.unwrap_err(), checked.unwrap_err()] {
            assert!(said.to_string().contains("In a sandbox"), "{said}");
        }
        let older = older.unwrap_err().to_string();
        assert!(older.starts_with("The daemon is older"), "{older}");
    }

    #[test]
    fn a_body_is_the_words_or_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("body.md");
        std::fs::write(&file, "From a file").unwrap();

        assert_eq!(body(None, None).unwrap(), "");
        assert_eq!(body(Some("Words".to_owned()), None).unwrap(), "Words");
        assert_eq!(body(None, Some(file)).unwrap(), "From a file");
        let missing = body(None, Some(dir.path().join("none"))).unwrap_err();
        assert!(missing.to_string().starts_with("Nothing was sent"));
    }
}
