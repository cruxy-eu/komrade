//! `komrade journal`: what happened on this daemon, for the user alone.
//!
//! What to print of what the daemon says is [`Following`]'s. This follows its stream, and prints.

mod following;
mod settings;

use std::io::{self, Write};
use std::result::Result;

use chrono::Local;
use clap::Args;
use komrade_control_client::StreamError;
use komrade_journal_client::{Entry, JournalClient, words};
use komrade_machine::prelude;

use self::following::{Following, Line, Notice};
use super::CmdError;
use super::asking::{Asks, as_who_asks};
use super::live::{Lost, Pauses, Stopped, TextOrJson};
use super::local_daemon::{ControlPlane, SocketArgs};

pub use settings::journal_config;

/// Arguments for `komrade journal`.
#[derive(Args)]
pub struct JournalArgs {
    /// Print what is there, and then each entry as it is made, until Ctrl-C
    #[arg(short, long)]
    pub follow: bool,

    /// Output format: `text` prints one line for each entry, and `json` one document on each line
    #[arg(short, long, value_enum, default_value = "text")]
    pub output: TextOrJson,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Print the entries that the daemon holds, the newest last.
pub async fn journal(args: JournalArgs) -> prelude::Result<(), CmdError> {
    let daemon = as_who_asks(args.daemon, Asks::from_env()?).await?;
    let printed = Printed::on(io::stdout(), io::stderr(), args.output);
    // Ctrl-C ends the process as it ends any other: there is nothing to put away.
    let stopped = if args.follow {
        follow(&daemon, printed).await
    } else {
        match print_tail(&daemon, printed).await {
            Ok(()) => return Ok(()),
            Err(stopped) => stopped,
        }
    };
    match stopped {
        Stopped::NobodyReads => Ok(()),
        Stopped::Failed(error) => Err(error.into()),
    }
}

async fn print_tail<W: Write, N: Write>(
    daemon: &ControlPlane,
    mut printed: Printed<W, N>,
) -> Result<(), Stopped> {
    let tail = daemon.journal().tail().await;
    let tail = tail.map_err(|error| Stopped::Failed(unread(daemon, &error)))?;
    printed.lines(Following::default().opened(None, tail))
}

/// Prints until nobody reads it, or it is certain that no daemon will serve this.
async fn follow<W: Write, N: Write>(daemon: &ControlPlane, mut printed: Printed<W, N>) -> Stopped {
    let journal = daemon.journal();
    let mut following = Following::default();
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
        pauses.begin_again();
    }
}

/// Why the journal cannot be read, in words.
fn unread(daemon: &ControlPlane, error: &StreamError) -> CmdError {
    match error {
        StreamError::NotAllowed => CmdError::failed(
            "The journal is for the user alone, and a session asks here. `komrade radio check` has the mail of this \
             session.",
        ),
        StreamError::NotProven => CmdError::failed(
            "The journal is for the user alone, and komrade does not know who asks here: the session that this token \
             is of has ended.",
        ),
        error => daemon.unread(error),
    }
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
            Line::Entry(entry) => Some(words::who(entry.actor.as_ref()).chars().count()),
            Line::Say(_) => None,
        });
        self.who = self.who.or(widths.max());
        let who = self.who.unwrap_or_default();
        for line in lines {
            match line {
                Line::Entry(entry) => {
                    let line = match self.output {
                        TextOrJson::Text => in_words(&entry, who),
                        TextOrJson::Json => {
                            let json = serde_json::to_string(&entry).map_err(io::Error::other)?;
                            words::escaped_json(&json)
                        }
                    };
                    writeln!(self.entries, "{line}")?;
                }
                // The entries go on when nobody hears this.
                Line::Say(notice) => {
                    self.entries.flush()?;
                    let _ = writeln!(self.notices, "-- {}", said(&notice));
                    let _ = self.notices.flush();
                }
            }
        }
        Ok(self.entries.flush()?)
    }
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
        Notice::Missing { entries, most } => {
            let (entries, are) = match entries {
                1 => ("1 entry".to_owned(), "is"),
                entries => (format!("{entries} entries"), "are"),
            };
            format!("{now}  {entries} {are} missing here: the daemon shows the last {most}.")
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use komrade_control_api::{Actor as Who, RunId, Token};
    use komrade_control_server::{
        ControlPlane as Served, ControlServer, ControlServerConfiguration, NotProven, Proofs,
    };
    use komrade_journal::{Actor, Happened, JournalConfig, Kind, MemoryJournalStore, Subject};
    use komrade_journal_server::JournalServer;
    use tokio::net::UnixListener;

    use super::*;
    use crate::cmd::local_daemon::tests::{OlderDaemon, Paper, at, soon};

    const OF_AN_AGENT: &str = "of-an-agent";

    /// Whoever shows [`OF_AN_AGENT`] is a session, and every other token is of one that ended.
    struct OneSession;

    impl Proofs for OneSession {
        async fn prove(&self, token: Token) -> Result<Who, NotProven> {
            if token != Token::new(OF_AN_AGENT).unwrap() {
                return Err(NotProven {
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
    async fn daemon_at(
        socket: &Path,
        store: &MemoryJournalStore,
        run: u64,
    ) -> (JournalServer, ControlServer) {
        let run = RunId::from_random_bits(run);
        let fresh = "7f3a9c".parse().unwrap();
        let config = JournalConfig::default();
        let journal = JournalServer::start(store.clone(), config, fresh, run).await;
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
        soon(print_tail(&mine(socket), paper)).await.unwrap();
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
        assert_eq!(said, "");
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
                stopped = follow(&mine, paper) => panic!("it stopped: {stopped:?}"),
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
            let tail = soon(print_tail(&agent, on_paper())).await.unwrap_err();
            let followed = soon(follow(&agent, on_paper())).await;

            for stopped in [tail, followed] {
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
        let closed = soon(follow(&mine(&socket), closed)).await;
        assert!(matches!(closed, Stopped::NobodyReads), "{closed:?}");

        for (socket, why) in [
            (dir.path().join("none.sock"), "No komrade daemon running"),
            (older, "older than this command"),
        ] {
            let paper = Printed::on(Paper::default(), Paper::default(), TextOrJson::Text);
            let Stopped::Failed(error) = soon(follow(&mine(&socket), paper)).await else {
                panic!("somebody reads it")
            };
            assert!(error.to_string().contains(why), "{error}");
        }
    }
}
