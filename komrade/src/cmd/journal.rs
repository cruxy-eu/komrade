//! `komrade journal`: what happened on this daemon, for the user alone.
//!
//! What to print of what the daemon says is [`Following`]'s. This follows its stream, and prints.

mod settings;

use std::io::{self, Write};
use std::result::Result;
use std::time::Duration;

use chrono::Local;
use clap::Args;
use komrade_control_client::{SendError, StreamError};
use komrade_journal_client::following::{Following, Line, Notice};
use komrade_journal_client::{Entry, EntryId, JournalClient, ReadAfterError, words};
use komrade_machine::prelude;
use serde::Serialize;

use crate::error::CmdError;
use crate::live::{Lost, Pauses, Stopped, TextOrJson, while_read};
use crate::local_daemon::asking::{Asks, as_who_asks};
use crate::local_daemon::{ControlPlane, SocketArgs};

pub use settings::journal_config;

/// Arguments for `komrade journal`.
#[derive(Args)]
pub struct JournalArgs {
    /// Print what is there, and then each entry as it is made, until Ctrl-C
    #[arg(short, long)]
    pub follow: bool,

    /// Print everything after this entry, as `entry-7f3a9c-816`: what this command says at its end, and the `id` in its
    /// JSON
    #[arg(long, value_name = "ENTRY")]
    pub since: Option<EntryId>,

    /// Output format: `text` prints one line for each entry, and `json` one document on each line
    #[arg(short, long, value_enum, default_value = "text")]
    pub output: TextOrJson,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Print the entries that the daemon holds, or those after one of them, the newest last.
pub async fn journal(args: JournalArgs) -> prelude::Result<(), CmdError> {
    let daemon = as_who_asks(args.daemon, Asks::from_env()?).await?;
    let printed = Printed::on(io::stdout(), io::stderr(), args.output);
    // Ctrl-C ends the process as it ends any other: there is nothing to put away.
    let stopped = if args.follow {
        while_read(io::stdout(), follow(&daemon, args.since.as_ref(), printed)).await
    } else {
        match print_once(&daemon, args.since.as_ref(), printed).await {
            Ok(()) => return Ok(()),
            Err(stopped) => stopped,
        }
    };
    match stopped {
        Stopped::NobodyReads => Ok(()),
        Stopped::Failed(error) => Err(error.into()),
    }
}

async fn print_once<W: Write, N: Write>(
    daemon: &ControlPlane,
    since: Option<&EntryId>,
    mut printed: Printed<W, N>,
) -> Result<(), Stopped> {
    let journal = daemon.journal();
    let mut following = since.map_or_else(Following::default, Following::since);
    if let Err(broke) = read_on(&journal, &mut following, &mut printed).await {
        return Err(broken_off(daemon, broke, since, &following));
    }
    let tail = match journal.tail().await {
        Ok(tail) => tail,
        Err(error) => {
            let why = unread(daemon, &error);
            return Err(Stopped::Failed(and_goes_on(why, since, &following)));
        }
    };
    printed.lines(following.opened(None, tail))?;
    if let Err(broke) = read_on(&journal, &mut following, &mut printed).await {
        return Err(broken_off(daemon, broke, since, &following));
    }
    let last = following.goes_on_from();
    printed.end(match (since, last) {
        (Some(since), Some(last)) if *since == last => Some(End::NothingSince),
        (_, last) => last.map(|entry| End::GoesOnFrom { entry }),
    })
}

/// Prints until nobody reads it, or it is certain that no daemon will serve this.
async fn follow<W: Write, N: Write>(
    daemon: &ControlPlane,
    since: Option<&EntryId>,
    mut printed: Printed<W, N>,
) -> Stopped {
    let journal = daemon.journal();
    let mut following = match begun(daemon, since, &mut printed).await {
        Ok(following) => following,
        Err(stopped) => return stopped,
    };
    let mut pauses = Pauses::new();
    loop {
        let ended = match follow_once(&journal, &mut following, &mut pauses, &mut printed).await {
            Ok(ended) => ended,
            Err(stopped) => return stopped,
        };
        // A daemon that was never heard is one to start first.
        let Some(lost) = Lost::of_stream(&ended).filter(|_| following.has_begun()) else {
            return Stopped::Failed(unread(daemon, &ended));
        };
        if let Err(stopped) = printed.lines(following.lost(lost.to_string())) {
            return stopped;
        }
        pauses.pause().await;
    }
}

/// Prints everything after `since`, when there is one. Once the daemon gave some of it, whoever follows asks for the rest
/// again.
async fn begun<W: Write, N: Write>(
    daemon: &ControlPlane,
    since: Option<&EntryId>,
    printed: &mut Printed<W, N>,
) -> Result<Following, Stopped> {
    let mut following = since.map_or_else(Following::default, Following::since);
    match read_on(&daemon.journal(), &mut following, printed).await {
        Ok(()) => Ok(following),
        Err(Broke::Stopped(stopped)) => Err(stopped),
        Err(_) if following.wants().as_ref() != since => Ok(following),
        Err(broke) => Err(broken_off(daemon, broke, since, &following)),
    }
}

/// Prints what one stream brings, and says how it ended.
async fn follow_once<W: Write, N: Write>(
    journal: &JournalClient,
    following: &mut Following,
    pauses: &mut Pauses,
    printed: &mut Printed<W, N>,
) -> Result<StreamError, Stopped> {
    let mut stream = match journal.follow().await {
        Ok(stream) => stream,
        Err(error) => return Ok(error),
    };
    loop {
        match stream.next().await {
            Ok(message) => printed.lines(following.heard(message))?,
            Err(error) => return Ok((*error).clone()),
        }
        while let Err(broke) = read_on(journal, following, printed).await {
            match broke {
                Broke::Stopped(stopped) => return Err(stopped),
                Broke::Unanswered(SendError::Unreachable | SendError::Unanswered { .. }) => {
                    return Ok(StreamError::Unreachable);
                }
                Broke::Unanswered(error) => {
                    printed.lines(following.not_read(error.to_string()))?;
                }
                Broke::Refused(refused) => {
                    printed.lines(following.not_read(refused.to_string()))?;
                }
                Broke::TookTooLong => {
                    let reason = "the daemon took too long to read them".to_owned();
                    printed.lines(following.not_read(reason))?;
                }
            }
        }
        pauses.begin_again();
    }
}

/// How long one answer may take. It is shorter than the client itself waits, which says the same of an answer that takes
/// too long as of a daemon that stopped: only the first is a daemon to go on with.
const READ_WITHIN: Duration = Duration::from_secs(10);

/// Why the entries that are wanted were not read.
enum Broke {
    Stopped(Stopped),
    Refused(ReadAfterError),
    Unanswered(SendError),
    TookTooLong,
}

/// Prints what is wanted before anything else, as far as the daemon has it.
async fn read_on<W: Write, N: Write>(
    journal: &JournalClient,
    following: &mut Following,
    printed: &mut Printed<W, N>,
) -> Result<(), Broke> {
    while let Some(after) = following.wants() {
        let answer = tokio::time::timeout(READ_WITHIN, journal.read(after)).await;
        let answer = answer.map_err(|_| Broke::TookTooLong)?;
        let read = answer.map_err(Broke::Unanswered)?;
        let read = read.map_err(Broke::Refused)?;
        printed
            .lines(following.read(read))
            .map_err(Broke::Stopped)?;
    }
    Ok(())
}

/// Why this command ends before it printed everything, and from where to go on.
fn broken_off(
    daemon: &ControlPlane,
    broke: Broke,
    since: Option<&EntryId>,
    following: &Following,
) -> Stopped {
    let why = match broke {
        Broke::Stopped(stopped) => return stopped,
        Broke::Refused(refused) => not_read(&refused),
        Broke::Unanswered(error) => unasked(daemon, &error),
        Broke::TookTooLong => CmdError::failed("The daemon took too long to read the entries."),
    };
    Stopped::Failed(and_goes_on(why, since, following))
}

/// `why`, with the last entry before what is not printed, when there is one after `since`.
fn and_goes_on(why: CmdError, since: Option<&EntryId>, following: &Following) -> CmdError {
    match following.goes_on_from().filter(|last| Some(last) != since) {
        None => why,
        Some(last) => CmdError::failed(format!(
            "{why} Not everything is printed: `komrade journal --since {last}` prints the rest."
        )),
    }
}

fn for_the_user_alone() -> CmdError {
    CmdError::failed(
        "The journal is for the user alone, and a session asks here. `komrade radio check` has the mail of this \
         session.",
    )
}

fn of_nobody() -> CmdError {
    CmdError::failed(
        "The journal is for the user alone, and komrade does not know who asks here: the session that this token is \
         of has ended.",
    )
}

/// Why the journal cannot be read, in words.
fn unread(daemon: &ControlPlane, error: &StreamError) -> CmdError {
    match error {
        StreamError::NotAllowed => for_the_user_alone(),
        StreamError::NotProven => of_nobody(),
        error => daemon.unread(error),
    }
}

/// The same of a daemon that gave no answer of its own.
fn unasked(daemon: &ControlPlane, error: &SendError) -> CmdError {
    match error {
        SendError::NotProven { .. } => of_nobody(),
        error => daemon.unread_answer(error),
    }
}

/// Why nothing is printed since an entry, in words.
fn not_read(refused: &ReadAfterError) -> CmdError {
    match refused {
        ReadAfterError::NotYours => for_the_user_alone(),
        ReadAfterError::AnotherJournal { .. } => CmdError::failed(format!(
            "No more is printed: {refused}. `komrade journal` prints what this one holds."
        )),
        ReadAfterError::LaterThanNewest { .. } | ReadAfterError::NotRead { .. } => {
            CmdError::failed(format!("No more is printed: {refused}."))
        }
    }
}

/// What is said below everything else.
enum End {
    /// Nothing came after the entry that was asked for.
    NothingSince,
    /// The last entry that was printed, with which the command can be asked for those after it.
    GoesOnFrom { entry: EntryId },
}

/// Where the lines go, and how they look: the entries, and apart from them what komrade says of itself.
struct Printed<W, N> {
    entries: W,
    notices: N,
    output: TextOrJson,
    /// How wide the column of who did it is: as the widest of the entries that are printed first.
    who: Option<usize>,
}

impl<W: Write, N: Write> Printed<W, N> {
    fn on(entries: W, notices: N, output: TextOrJson) -> Self {
        Self {
            entries,
            notices,
            output,
            who: None,
        }
    }

    fn lines(&mut self, lines: Vec<Line>) -> Result<(), Stopped> {
        let widths = lines.iter().filter_map(|line| match line {
            Line::Entry { entry, .. } => Some(words::who(entry.actor.as_ref()).chars().count()),
            Line::Say(_) => None,
        });
        self.who = self.who.or(widths.max());
        let who = self.who.unwrap_or_default();
        for line in lines {
            match line {
                Line::Entry { id, entry } => {
                    let line = match self.output {
                        TextOrJson::Text => in_words(&entry, who),
                        TextOrJson::Json => {
                            let json = serde_json::to_string(&WithId { id, entry })
                                .map_err(io::Error::other)?;
                            words::escaped_json(&json)
                        }
                    };
                    writeln!(self.entries, "{line}")?;
                }
                Line::Say(notice) => self.say(&said(&notice))?,
            }
        }
        Ok(self.entries.flush()?)
    }

    /// The entries go on when nobody hears this.
    fn say(&mut self, words: &str) -> Result<(), Stopped> {
        self.entries.flush()?;
        let _ = writeln!(self.notices, "-- {words}");
        let _ = self.notices.flush();
        Ok(())
    }

    /// Says `end` below everything else. A script has the ID of each entry in its JSON.
    fn end(&mut self, end: Option<End>) -> Result<(), Stopped> {
        match (self.output, end) {
            (TextOrJson::Text, Some(End::NothingSince)) => {
                self.say("Nothing happened after that entry.")
            }
            (TextOrJson::Text, Some(End::GoesOnFrom { entry })) => self.say(&format!(
                "`komrade journal --since {entry}` prints what comes after this."
            )),
            (TextOrJson::Json, _) | (_, None) => Ok(()),
        }
    }
}

/// An entry in the JSON of this command: as the daemon says it, with what `--since` takes.
#[derive(Serialize)]
struct WithId {
    /// A script would keep that of an entry that is not kept, and miss the one that gets its number next.
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<EntryId>,
    #[serde(flatten)]
    entry: Box<Entry>,
}

fn in_words(entry: &Entry, width: usize) -> String {
    let at = entry.at.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S");
    let who = words::who(entry.actor.as_ref());
    let what = words::what(entry, &Local);
    format!("{:>5}  {at}  {who:<width$}  {what}", entry.number)
}

fn said(notice: &Notice) -> String {
    let now = Local::now().format("%H:%M:%S");
    match notice {
        Notice::Nothing => "Nothing is in the journal yet.".to_owned(),
        Notice::Lost { reason } => {
            format!("{now}  Lost contact: {reason}. Following goes on as soon as it is back.")
        }
        Notice::AnotherJournal => {
            format!(
                "{now}  This is another journal, whose numbers have nothing to do with those before."
            )
        }
        Notice::GivenAgain { from } => format!(
            "{now}  The daemon started again, and gives the numbers from {from} on once more: what was printed with \
             them before was not kept."
        ),
        Notice::NotKept { reason } => format!("{now}  What happens now is not kept: {reason}."),
        Notice::KeptAgain => format!("{now}  What happens is kept again."),
        Notice::Missing { entries } => {
            let (entries, are) = counted(*entries);
            format!(
                "{now}  {entries} {are} missing here: never kept, let go since, or not shown in time."
            )
        }
        Notice::Unreadable { number, reason } => {
            format!("{now}  The entry {number} is kept and cannot be read: {reason}.")
        }
        Notice::NotRead {
            entries,
            after,
            reason,
        } => {
            let (entries, are) = counted(*entries);
            let again = after.as_ref().map_or_else(String::new, |after| {
                format!(" `komrade journal --since {after}` asks for them again.")
            });
            format!("{now}  {entries} {are} not printed here: {reason}.{again}")
        }
    }
}

fn counted(entries: u64) -> (String, &'static str) {
    match entries {
        1 => ("1 entry".to_owned(), "is"),
        entries => (format!("{entries} entries"), "are"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use komrade_control_api::{Actor as Who, RunId, Token};
    use komrade_control_server::{
        ControlPlane as Served, ControlServer, ControlServerConfiguration, NotProven, Proofs,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use komrade_journal::{
        Actor, Cut, Entry as Made, EntryNumber, Happened, JournalConfig, JournalStore,
        JournalStoreError, JournalStores, Keep, KeptJournal, Kind, MemoryJournalStore, Page,
        Subject, Timestamp,
    };
    use komrade_journal_server::JournalServer;
    use komrade_kernel::JournalId;
    use tokio::net::UnixListener;

    use super::*;
    use crate::local_daemon::tests::{OlderDaemon, Paper, at, soon};

    const OF_AN_AGENT: &str = "of-an-agent";

    /// Whoever shows [`OF_AN_AGENT`] is a session, and every other token is of one that ended.
    struct OneSession;

    impl Proofs for OneSession {
        async fn prove(&self, token: Token) -> Result<Who, NotProven> {
            if token != Token::new(OF_AN_AGENT).unwrap() {
                return Err(NotProven::DoesNotHold {
                    reason: "its session has ended".to_owned(),
                });
            }
            Ok(Who::Session {
                id: "a1b2c3d4".into(),
                address: Some("claude@kp/api".parse().unwrap()),
            })
        }
    }

    /// A daemon with nothing but the journal in `store`, in the run `run`.
    async fn daemon_at<S: JournalStores + Clone + 'static>(
        socket: &Path,
        store: &S,
        run: u64,
    ) -> (JournalServer, ControlServer) {
        let run = RunId::from_random_bits(run);
        let fresh = "7f3a9c".parse().unwrap();
        let config = JournalConfig::default();
        let journal = JournalServer::start(store.clone(), config, fresh, run)
            .await
            .unwrap();
        let mut plane = Served::new(ControlServerConfiguration::default());
        plane.mount(journal.clone()).unwrap();
        plane.prove_with(OneSession);
        let listener = UnixListener::bind(socket).unwrap();
        (journal, ControlServer::start(plane, listener))
    }

    fn change_on(branch: &str) -> Happened {
        Happened {
            actor: None,
            subject: Some(Subject::Change {
                repository: "github.com/acme/widgets".parse().unwrap(),
                branch: komrade_kernel::BranchName::new(branch).unwrap(),
            }),
            kind: Kind::ChangeAppeared,
        }
    }

    fn sent_by(address: &str) -> Happened {
        Happened {
            actor: Some(Actor::Session {
                address: address.parse().unwrap(),
            }),
            subject: Some(Subject::Message {
                id: "msg-7f3a9c-813".parse().unwrap(),
                safehouse: None,
            }),
            kind: Kind::MessageHandedOver {
                to: "tom".parse().unwrap(),
            },
        }
    }

    fn mine(socket: &Path) -> ControlPlane {
        ControlPlane::at(at(socket)).unwrap()
    }

    /// What `komrade journal` prints of the daemon at `socket` once it has `entries`.
    async fn printed_of(entries: usize, socket: &Path, output: TextOrJson) -> (String, String) {
        soon(async {
            loop {
                let printed = printed(socket, output).await;
                if printed.0.lines().count() == entries {
                    return printed;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
    }

    /// What `komrade journal` prints of the daemon at `socket`: the entries, and what it says of itself.
    async fn printed(socket: &Path, output: TextOrJson) -> (String, String) {
        let (entries, notices) = (Paper::default(), Paper::default());
        let paper = Printed::on(entries.clone(), notices.clone(), output);
        soon(print_once(&mine(socket), None, paper)).await.unwrap();
        (entries.text(), notices.text())
    }

    #[tokio::test]
    async fn the_tail_is_one_line_for_each_entry_with_the_newest_last() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let (journal, _daemon) = daemon_at(&socket, &MemoryJournalStore::new(), 1).await;
        journal.record(change_on("fix-inbox"));
        journal.record(sent_by("claude@kp/api"));
        let (entries, said) = printed_of(3, &socket, TextOrJson::Text).await;

        let lines: Vec<_> = entries.lines().collect();
        let [started, appeared, handed] = lines[..] else {
            panic!("three entries: {entries}")
        };
        assert!(started.starts_with("    1  20"), "{started}");
        assert!(started.ends_with("  komrade        started"), "{started}");
        assert!(appeared.starts_with("    2  20"), "{appeared}");
        let ends = "  -              branch fix-inbox of github.com/acme/widgets appeared";
        assert!(appeared.ends_with(ends), "{appeared}");
        assert!(handed.contains("  claude@kp/api  handed msg-7f3a9c-813 to tom"));
        let from = "-- `komrade journal --since entry-7f3a9c-3` prints what comes after this.\n";
        assert_eq!(said, from);
    }

    #[tokio::test]
    async fn json_is_one_document_on_a_line_and_shows_what_a_name_hides() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let (journal, _daemon) = daemon_at(&socket, &MemoryJournalStore::new(), 1).await;
        let branch = "fix\u{202e}\u{e0041}\u{9b}inbox";
        journal.record(change_on(branch));
        journal.record(change_on("main"));

        let (entries, _) = printed_of(3, &socket, TextOrJson::Json).await;

        assert!(
            entries.contains(r"fix\u202e\udb40\udc41\u009binbox"),
            "{entries}"
        );
        let read: Vec<serde_json::Value> = entries
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(read[1]["subject"]["branch"], branch);
        assert_eq!(read[2]["number"], 3);
        assert_eq!(read[2]["id"], "entry-7f3a9c-3");
    }

    #[tokio::test]
    async fn following_goes_on_with_a_daemon_that_started_again() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let store = MemoryJournalStore::new();
        let (journal, daemon) = daemon_at(&socket, &store, 1).await;
        journal.record(change_on("before"));
        let (entries, notices) = (Paper::default(), Paper::default());
        let paper = Printed::on(entries.clone(), notices.clone(), TextOrJson::Text);
        let mine = mine(&socket);

        let restarts = async {
            entries.until("branch before").await;
            journal.record(change_on("while-followed"));
            entries.until("branch while-followed").await;
            daemon.stop().await;
            std::fs::remove_file(&socket).unwrap();
            notices.until("Lost contact").await;
            let (journal, _daemon) = daemon_at(&socket, &store, 2).await;
            journal.record(change_on("after"));
            entries.until("branch after").await;
        };
        soon(async {
            tokio::select! {
                stopped = follow(&mine, None, paper) => panic!("it stopped: {stopped:?}"),
                () = restarts => {}
            }
        })
        .await;

        let entries = entries.text();
        let numbers: Vec<_> = entries
            .lines()
            .map(|line| line.split_whitespace().next().unwrap())
            .collect();
        assert_eq!(numbers, ["1", "2", "3", "4", "5"], "{entries}");
        assert!(entries.contains("started; the entry before this one is of "));
        let said = notices.text();
        assert_eq!(said.lines().count(), 1, "that it lost contact: {said}");
    }

    #[tokio::test]
    async fn since_an_entry_there_is_what_comes_after_it_or_a_word_why_not() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let (journal, _daemon) = daemon_at(&socket, &MemoryJournalStore::new(), 1).await;
        // More than one answer has, and more than the daemon holds.
        for _ in 0..2_600 {
            journal.record(change_on("fix-inbox"));
        }
        journal.stop(std::time::Duration::from_secs(60)).await;
        let since = async |entry: &str| {
            let (entries, notices) = (Paper::default(), Paper::default());
            let paper = Printed::on(entries.clone(), notices.clone(), TextOrJson::Text);
            let entry = entry.parse().unwrap();
            let printed = soon(print_once(&mine(&socket), Some(&entry), paper)).await;
            let numbers = entries.text();
            let numbers = numbers.lines().map(|line| {
                let number = line.split_whitespace().next().unwrap();
                number.parse::<u64>().unwrap()
            });
            (printed, numbers.collect::<Vec<_>>(), notices.text())
        };

        let (printed, numbers, _) = since("entry-7f3a9c-1").await;
        printed.unwrap();
        assert_eq!(numbers, (2..=2_601).collect::<Vec<_>>());
        let (printed, numbers, said) = since("entry-7f3a9c-2601").await;
        printed.unwrap();
        assert!(numbers.is_empty());
        assert_eq!(said, "-- Nothing happened after that entry.\n");

        for (entry, why) in [
            (
                "entry-7f3a9c-2602",
                "its newest entry is `entry-7f3a9c-2601`",
            ),
            (
                "entry-000000-1",
                "of the journal `000000`, and this one is `7f3a9c`",
            ),
        ] {
            let (printed, ..) = since(entry).await;
            let Err(Stopped::Failed(error)) = printed else {
                panic!("nothing is after {entry}")
            };
            assert!(error.to_string().contains(why), "{error}");
        }
    }

    /// A store of which the second page and the third do not come.
    #[derive(Clone)]
    struct TwoPagesAreLost {
        kept: MemoryJournalStore,
        asked: Arc<AtomicUsize>,
        how: LostPage,
    }

    #[derive(Clone, Copy)]
    enum LostPage {
        Fails,
        /// The daemon breaks the connection off, as one that stops in the middle of it.
        BreaksOff,
    }

    impl TwoPagesAreLost {
        fn new(how: LostPage) -> Self {
            let (kept, asked) = (MemoryJournalStore::new(), Arc::default());
            Self { kept, asked, how }
        }
    }

    impl JournalStores for TwoPagesAreLost {
        type JournalStore = Self;

        fn journal(&self) -> &Self {
            self
        }
    }

    impl JournalStore for TwoPagesAreLost {
        async fn load(&self, tail: usize) -> Result<Option<KeptJournal>, JournalStoreError> {
            self.kept.load(tail).await
        }

        async fn append(&self, of: &JournalId, entries: &[Made]) -> Result<(), JournalStoreError> {
            self.kept.append(of, entries).await
        }

        async fn page(
            &self,
            of: &JournalId,
            after: Option<EntryNumber>,
            most: usize,
        ) -> Result<Option<Page>, JournalStoreError> {
            let before = self.asked.fetch_add(1, Ordering::SeqCst);
            match self.how {
                _ if !(1..=2).contains(&before) => self.kept.page(of, after, most).await,
                LostPage::Fails => Err(JournalStoreError::Unavailable {
                    reason: "the disk is slow".to_owned(),
                }),
                LostPage::BreaksOff => panic!("the daemon stops in the middle of it"),
            }
        }

        async fn cut(
            &self,
            of: &JournalId,
            keep: Keep,
            now: Timestamp,
        ) -> Result<Cut, JournalStoreError> {
            self.kept.cut(of, keep, now).await
        }
    }

    fn numbers_in(printed: &str) -> Vec<u64> {
        let first = printed.lines().map(|line| line.split_whitespace().next());
        first.map(|it| it.unwrap().parse().unwrap()).collect()
    }

    #[tokio::test]
    async fn what_is_not_read_ends_the_command_with_the_entry_to_go_on_from() {
        let dir = tempfile::tempdir().unwrap();
        for how in [LostPage::Fails, LostPage::BreaksOff] {
            let socket = dir.path().join(format!("daemon-{}.sock", how as u8));
            let (journal, _daemon) = daemon_at(&socket, &TwoPagesAreLost::new(how), 1).await;
            for _ in 0..2_600 {
                journal.record(change_on("fix-inbox"));
            }
            journal.stop(Duration::from_secs(60)).await;
            let entries = Paper::default();
            let paper = Printed::on(entries.clone(), Paper::default(), TextOrJson::Text);
            let first = "entry-7f3a9c-1".parse().unwrap();

            let ended = soon(print_once(&mine(&socket), Some(&first), paper)).await;

            let Err(Stopped::Failed(error)) = ended else {
                panic!("a gap is no success")
            };
            let error = error.to_string();
            assert!(error.contains("--since entry-7f3a9c-501`"), "{error}");
            assert_eq!(numbers_in(&entries.text()), (2..=501).collect::<Vec<_>>());
        }
    }

    #[tokio::test]
    async fn a_read_that_breaks_off_is_asked_again_once_the_daemon_is_back() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let store = TwoPagesAreLost::new(LostPage::BreaksOff);
        let (journal, _daemon) = daemon_at(&socket, &store, 1).await;
        for _ in 0..2_600 {
            journal.record(change_on("fix-inbox"));
        }
        journal.stop(Duration::from_secs(60)).await;
        journal.record(change_on("the-last"));
        let (entries, notices) = (Paper::default(), Paper::default());
        let paper = Printed::on(entries.clone(), notices.clone(), TextOrJson::Text);
        let (mine, first) = (mine(&socket), "entry-7f3a9c-1".parse().unwrap());

        soon(async {
            tokio::select! {
                stopped = follow(&mine, Some(&first), paper) => {
                    panic!("it stopped: {stopped:?}")
                }
                _ = entries.until("branch the-last") => {}
            }
        })
        .await;

        assert_eq!(numbers_in(&entries.text()), (2..=2_602).collect::<Vec<_>>());
        let said = notices.text();
        assert_eq!(said.lines().count(), 1, "{said}");
        assert!(said.contains("Lost contact"), "{said}");
    }

    #[tokio::test]
    async fn a_session_is_refused_and_told_why_also_with_the_token_of_one_that_ended() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let (journal, _daemon) = daemon_at(&socket, &MemoryJournalStore::new(), 1).await;
        journal.record(change_on("fix-inbox"));
        let paper = Paper::default();
        let on_paper = || Printed::on(paper.clone(), Paper::default(), TextOrJson::Text);

        for (token, why) in [
            (OF_AN_AGENT, "a session asks here"),
            ("of-one-that-ended", "has ended"),
        ] {
            let asks = Asks::WithToken(Token::new(token).unwrap());
            let agent = soon(as_who_asks(at(&socket), asks)).await.unwrap();
            let first = "entry-7f3a9c-1".parse().unwrap();
            let mut refused = Vec::new();
            for since in [None, Some(&first)] {
                let once = soon(print_once(&agent, since, on_paper())).await;
                refused.push(once.unwrap_err());
                refused.push(soon(follow(&agent, since, on_paper())).await);
            }

            for stopped in refused {
                let Stopped::Failed(error) = stopped else {
                    panic!("somebody reads it")
                };
                let error = error.to_string();
                assert!(error.contains("for the user alone"), "{error}");
                assert!(error.contains(why), "{error}");
            }
        }
        assert_eq!(paper.text(), "");
    }

    #[tokio::test]
    async fn it_ends_when_nobody_reads_it_and_where_no_daemon_serves_it() {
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
        let (journal, _daemon) = daemon_at(&socket, &MemoryJournalStore::new(), 1).await;
        journal.record(change_on("fix-inbox"));
        let older = dir.path().join("older.sock");
        let _older = OlderDaemon::default().listen(&older);

        let closed = Printed::on(Closed, Paper::default(), TextOrJson::Text);
        let closed = soon(follow(&mine(&socket), None, closed)).await;
        assert!(matches!(closed, Stopped::NobodyReads), "{closed:?}");

        for (socket, why) in [
            (dir.path().join("none.sock"), "No komrade daemon running"),
            (older, "older than this command"),
        ] {
            let paper = Printed::on(Paper::default(), Paper::default(), TextOrJson::Text);
            let Stopped::Failed(error) = soon(follow(&mine(&socket), None, paper)).await else {
                panic!("somebody reads it")
            };
            assert!(error.to_string().contains(why), "{error}");
        }
    }
}
