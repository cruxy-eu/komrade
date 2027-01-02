//! The clients of the tmux server: the terminal windows of the user, and those that draw a stream.
//!
//! A client that draws a stream is a tmux client like any other, and tmux would pick it when it was used last. So the
//! server holds the processes of those clients in an option, which every komrade on the machine reads.

use crate::TmuxError;
use crate::client::{Backend, Client, Execute, Operations, whole_line, whole_lines};

/// The option of the server that holds the process of each client that draws a stream, each between two spaces.
pub(super) const STREAMS: &str = "@komrade_streams";

pub(super) const FORMAT: &str = "#{client_name}\t#{client_pid}\t#{session_id}\t#{client_activity}\t#{m:* #{client_pid} *,#{@komrade_streams}}\t#{client_flags}";

/// A client that shows a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TmuxClient {
    /// As `switch-client` takes it: `/dev/ttys004`.
    pub(super) name: String,
    pub(super) process: u32,
    /// The ID of the session it shows.
    pub(super) session: String,
    /// When the user last did something in it, in seconds.
    pub(super) last_used: u64,
    pub(super) draws: Draws,
}

/// Where a client draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Draws {
    /// In a terminal window of the user.
    Window,
    /// In a [`TmuxStream`](super::TmuxStream).
    Stream,
}

/// Every client that is not suspended. An error when tmux did not tell all of each: one that is missing would be taken for
/// one that is gone.
pub(super) fn all<B: Backend>(tmux: &Client<B>) -> Result<Vec<TmuxClient>, TmuxError> {
    let listed = whole_lines("the clients", FORMAT, |format| {
        tmux.list_clients().format(format).execute()
    });
    Ok(parse(&listed?))
}

/// Those that show the session at `target`.
pub(super) fn showing<B: Backend>(
    tmux: &Client<B>,
    target: &str,
) -> Result<Vec<TmuxClient>, TmuxError> {
    let listed = whole_lines("the clients", FORMAT, |format| {
        let clients = tmux.list_clients().format(format);
        clients.target_session(target).execute()
    });
    Ok(parse(&listed?))
}

/// The name of the client that a command from here is about, among the terminal windows of the user: the one that tmux
/// takes itself, or else the last used one, first of those that show the same session. `None` when none is open.
pub(super) fn of_the_user<B: Backend>(tmux: &Client<B>) -> Result<Option<String>, TmuxError> {
    let clients = all(tmux)?;
    let taken = whole_line("the client", "#{client_name}", |format| {
        tmux.display_message(format).execute()
    })?;
    Ok(instead_of(&taken, &clients).map(|client| client.name.clone()))
}

fn instead_of<'a>(taken: &str, clients: &'a [TmuxClient]) -> Option<&'a TmuxClient> {
    let taken = clients.iter().find(|client| client.name == taken);
    if let Some(taken) = taken.filter(|client| client.draws == Draws::Window) {
        return Some(taken);
    }
    let shows_the_same = |client: &TmuxClient| taken.is_some_and(|t| t.session == client.session);
    clients
        .iter()
        .filter(|client| client.draws == Draws::Window)
        .max_by_key(|client| (shows_the_same(client), client.last_used))
}

/// Strike the clients that are gone from [`STREAMS`]: their process IDs may come to be those of others.
///
/// A client is marked while it is attached, so one that was marked before the clients are listed, and is not among
/// them, is gone. Each is struck by tmux itself, so one that is marked meanwhile stays.
pub(super) fn strike_gone<B: Backend>(tmux: &Client<B>) -> Result<(), TmuxError> {
    let marked = tmux.display_message(&format!("#{{{STREAMS}}}")).execute()?;
    if marked.trim().is_empty() {
        return Ok(());
    }
    let clients = all(tmux)?;
    let processes = marked.split_whitespace().filter_map(|p| p.parse().ok());
    for gone in processes.filter(|p: &u32| clients.iter().all(|client| client.process != *p)) {
        tmux.set_option(STREAMS)
            .server()
            .expanded()
            .value(&format!("#{{s/ {gone} //:{STREAMS}}}"))
            .execute()?;
    }
    Ok(())
}

/// Reads lines in [`FORMAT`]. Lines that do not parse are left out, and so are the clients that are suspended or locked:
/// they show nothing and take no command. tmux 3.8 does not list those itself, and tmux 3.6 does.
fn parse(lines: &[String]) -> Vec<TmuxClient> {
    let read = |line: &String| {
        let mut fields = line.split('\t');
        let client = TmuxClient {
            name: fields.next()?.to_owned(),
            process: fields.next()?.parse().ok()?,
            session: fields.next()?.to_owned(),
            last_used: fields.next()?.parse().ok()?,
            draws: match fields.next()? {
                "1" => Draws::Stream,
                _ => Draws::Window,
            },
        };
        let is_suspended = fields.next()?.split(',').any(|flag| flag == "suspended");
        (!is_suspended).then_some(client)
    };
    lines.iter().filter_map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::test_helpers::{CUT, MockBackend};

    fn client(name: &str, session: &str, last_used: u64, draws: Draws) -> TmuxClient {
        TmuxClient {
            name: name.to_owned(),
            process: 1,
            session: session.to_owned(),
            last_used,
            draws,
        }
    }

    fn picked(taken: &str, clients: &[TmuxClient]) -> Option<String> {
        instead_of(taken, clients).map(|client| client.name.clone())
    }

    #[test]
    fn the_client_that_tmux_takes_is_taken_when_it_is_a_window() {
        let clients = [
            client("here", "$1", 10, Draws::Window),
            client("later", "$1", 20, Draws::Window),
        ];

        assert_eq!(picked("here", &clients).as_deref(), Some("here"));
    }

    #[test]
    fn in_place_of_a_stream_the_last_window_on_its_session_is_taken_and_then_any() {
        let stream = client("stream", "$1", 90, Draws::Stream);
        let elsewhere = client("elsewhere", "$2", 50, Draws::Window);
        let older = client("older", "$2", 40, Draws::Window);
        let same = client("same", "$1", 5, Draws::Window);

        let clients = [stream.clone(), elsewhere.clone(), older.clone()];
        assert_eq!(picked("stream", &clients).as_deref(), Some("elsewhere"));
        let clients = [stream.clone(), elsewhere, older, same];
        assert_eq!(picked("stream", &clients).as_deref(), Some("same"));
        assert_eq!(picked("stream", &[stream]), None);
        assert_eq!(picked("", &[]), None);
    }

    #[test]
    fn a_client_that_tmux_had_no_time_to_tell_of_is_not_left_out() {
        let whole = "/dev/ttys004\t40\t$1\t10\t1\tattached,UTF-8\n";
        let cut = [
            "",
            "/dev/ttys009\t",
            "/dev/ttys009\t41\t",
            "/dev/ttys009\t41\t$1\t",
            "/dev/ttys009\t41\t$1\t10\t",
            "/dev/ttys009\t41\t$1\t10\t0\t",
        ];
        for cut in cut {
            let backend = MockBackend::new().with_stdout(&format!("{whole}{cut}{CUT}\n"));
            let listed = all(&Client::with_backend(&backend));
            assert!(
                matches!(listed, Err(TmuxError::NotRead { .. })),
                "{cut:?}: {listed:?}"
            );
        }
    }

    #[test]
    fn no_stream_is_struck_for_a_line_that_was_cut() {
        let cut = format!("/dev/ttys009\t{CUT}\n");
        let backend = MockBackend::new().with_responses(vec![" 40  41 \n", &cut, "", ""]);

        let struck = strike_gone(&Client::with_backend(&backend));

        assert!(
            matches!(struck, Err(TmuxError::NotRead { .. })),
            "{struck:?}"
        );
        assert_eq!(backend.all_args().len(), 2);
    }

    #[test]
    fn a_client_that_is_suspended_is_none() {
        let lines = [
            "/dev/pts/1\t40\t$1\t10\t1\tattached,focused,suspended,UTF-8".to_owned(),
            "/dev/pts/2\t41\t$1\t20\t0\tattached,focused,UTF-8".to_owned(),
        ];

        let mut there = client("/dev/pts/2", "$1", 20, Draws::Window);
        there.process = 41;
        assert_eq!(parse(&lines), [there]);
    }

    #[test]
    fn only_the_streams_that_are_gone_are_struck() {
        let backend = MockBackend::new().with_responses(vec![
            " 40  41 \n",
            "/dev/ttys009\t41\t$1\t10\t1\tattached,UTF-8\n",
            "",
        ]);

        strike_gone(&Client::with_backend(&backend)).unwrap();

        let struck = "#{s/ 40 //:@komrade_streams}";
        assert_eq!(backend.all_args().len(), 3);
        assert_eq!(
            backend.last_args(),
            ["set-option", "-s", "-F", "@komrade_streams", struck]
        );
    }
}
