//! Sessions on a tmux server of the test itself, which reads no configuration and ends with the test.
//! tmux gets no environment but the way to its program, as from a daemon that the system starts, and `/bin/sh` as its
//! shell.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use backon::{BlockingRetryable, ConstantBuilder};
use komrade_pty::{
    Pty, PtyBackend, PtyName, PtySize, PtyStream, RenameError, Running, Sizing, StreamEnd, Streamed,
};
use komrade_session::{
    Question, QuestionAnswer, Seat as _, SeatError, SeatName, Show, Sits, TerminalName,
};
use komrade_session_conformance::{SeatUnderTest, check_seat};
use komrade_tmux::client::{
    Args, Backend, Client, CmdBuilder, Execute, Hangs, Operations, RawBackend, Swapped,
};
use komrade_tmux::{
    Context, TmuxEnvironment, TmuxError, TmuxPty, TmuxPtyBackend, TmuxSeat, TmuxStream,
};
use rustix::process::{Pid, Signal, kill_process};
use tempfile::TempDir;

const SIZE: PtySize = PtySize {
    columns: 100,
    rows: 30,
};

/// How long anything may take until a test fails.
const PATIENCE: Duration = Duration::from_secs(20);

struct WithoutEnvironment(RawBackend, Duration);

impl Backend for WithoutEnvironment {
    fn command<A: Args>(&self, args: &A) -> Command {
        let mut command = self.0.command(args);
        // One by one, because whoever starts it another way can read that, and not `env_clear`.
        for (name, _) in std::env::vars_os().filter(|(name, _)| name != "PATH") {
            command.env_remove(name);
        }
        // Without one, tmux runs the lines of these tests with the login shell of the user, and fish refuses them.
        command.env("SHELL", "/bin/sh");
        command
    }

    fn answers_within(&self) -> Duration {
        self.1
    }

    fn hangs(&self) -> &Hangs {
        self.0.hangs()
    }
}

struct Tmux {
    backend: WithoutEnvironment,
}

impl Tmux {
    fn on(socket: &Path) -> Arc<Self> {
        Self::that_answers_within(PATIENCE, socket)
    }

    fn that_answers_within(within: Duration, socket: &Path) -> Arc<Self> {
        Arc::new(Self {
            backend: WithoutEnvironment(RawBackend::on_socket(socket), within),
        })
    }
}

impl Context for Tmux {
    type Backend = WithoutEnvironment;

    fn backend(&self) -> &WithoutEnvironment {
        &self.backend
    }
}

struct Server {
    tmux: Arc<Tmux>,
    dir: TempDir,
}

/// The arguments of a tmux command as they are.
struct Line<'a>(&'a [&'a str]);

impl Args for Line<'_> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        for arg in self.0 {
            builder.arg(arg);
        }
    }
}

impl Server {
    /// A server with a session for each of `names`, in which `cat` runs.
    fn with(names: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let tmux = Tmux::on(&dir.path().join("tmux"));
        let server = Self { tmux, dir };
        for name in names {
            server
                .sessions()
                .spawn("cat", &PtyName::new(*name), server.dir.path())
                .unwrap();
        }
        server
    }

    fn sessions(&self) -> TmuxPtyBackend<Tmux> {
        TmuxPtyBackend::new(Arc::clone(&self.tmux))
    }

    /// The seat of the user, for whoever sits at none.
    fn seat(&self) -> TmuxSeat<Tmux> {
        let environment = TmuxEnvironment {
            sits: Sits::Outside,
            pane: None,
        };
        TmuxSeat::new(self.sessions(), environment)
    }

    fn session(&self, name: &str) -> TmuxPty<Tmux> {
        self.sessions().connect(&PtyName::new(name)).unwrap()
    }

    fn stream(&self, name: &str) -> Arc<TmuxStream<Tmux>> {
        let stream = self.session(name).stream(SIZE, Sizing::Fits);
        Arc::new(stream.unwrap())
    }

    fn run(&self, args: &[&str]) {
        let ran = self.tmux.backend().command(&Line(args)).output().unwrap();
        assert!(ran.status.success(), "{args:?}: {ran:?}");
    }

    fn says(&self, session: &str, format: &str) -> String {
        let tmux = Client::with_backend(self.tmux.backend());
        let target = format!("={session}:");
        told(|| tmux.display_message(format).target(&target).execute())
    }

    /// What tmux says of each client, for `format`.
    fn clients(&self, format: &str) -> Vec<String> {
        let tmux = Client::with_backend(self.tmux.backend());
        told(|| tmux.list_clients(format).execute())
    }

    /// The process of each client that shows `session`.
    fn clients_of(&self, session: &str) -> Vec<u32> {
        let listed = self.clients("#{client_session}\t#{client_pid}");
        let shown = listed.iter().filter_map(|line| line.split_once('\t'));
        shown
            .filter(|(shows, _)| *shows == session)
            .map(|(_, process)| process.parse().unwrap())
            .collect()
    }

    /// A terminal window of the user that shows `session`: a client that is no stream.
    fn window(&self, session: &str) -> Window {
        let target = format!("={session}:");
        let mut attach =
            self.tmux
                .backend()
                .command(&Line(&["-C", "attach-session", "-t", &target]));
        attach.stdin(Stdio::piped()).stdout(Stdio::null());
        let window = Window(attach.spawn().unwrap());
        until("the window is open", || {
            self.clients_of(session).contains(&window.0.id())
        });
        window
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self
            .tmux
            .backend()
            .command(&Line(&["kill-server"]))
            .output();
    }
}

struct Window(Child);

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[track_caller]
fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let every = Duration::from_millis(50);
    let looks = (PATIENCE.as_millis() / every.as_millis()) as usize;
    let seen = (|| is_so().then_some(()).ok_or(()))
        .retry(
            ConstantBuilder::default()
                .with_delay(every)
                .with_max_times(looks),
        )
        .call();
    assert!(seen.is_ok(), "it does not come to this: {what}");
}

/// What `ask` has tmux tell. It is asked again when it had no time to tell all.
#[track_caller]
fn told<T>(ask: impl Fn() -> Result<T, TmuxError>) -> T {
    let mut told = None;
    until("tmux tells all", || match ask() {
        Err(TmuxError::NotRead { .. }) => false,
        other => {
            told = Some(other.unwrap());
            true
        }
    });
    told.unwrap()
}

/// What a stream draws, read on a thread, so that a test that waits in vain fails. The stream is detached with it.
struct Drawn {
    stream: Arc<TmuxStream<Tmux>>,
    received: Receiver<Streamed>,
}

impl Drop for Drawn {
    fn drop(&mut self) {
        self.stream.detach();
    }
}

impl Drawn {
    fn by(stream: &Arc<TmuxStream<Tmux>>) -> Self {
        let read = Arc::clone(stream);
        let (send, received) = channel();
        std::thread::spawn(move || {
            loop {
                let next = read.next();
                let is_end = matches!(next, Streamed::Ended(_));
                if send.send(next).is_err() || is_end {
                    return;
                }
            }
        });
        Self {
            stream: Arc::clone(stream),
            received,
        }
    }

    #[track_caller]
    fn until(&self, text: &str) {
        let mut drawn = Vec::new();
        while !String::from_utf8_lossy(&drawn).contains(text) {
            match self.received.recv_timeout(PATIENCE).unwrap() {
                Streamed::Bytes(bytes) => drawn.extend(bytes),
                Streamed::Ended(end) => panic!("it ended without `{text}`: {end:?}"),
            }
        }
    }

    #[track_caller]
    fn end(&self) -> StreamEnd {
        loop {
            if let Streamed::Ended(end) = self.received.recv_timeout(PATIENCE).unwrap() {
                return end;
            }
        }
    }
}

#[test]
fn a_session_is_drawn_and_typed_in_without_any_environment() {
    let server = Server::with(&["fix"]);
    let stream = server.stream("fix");
    let drawn = Drawn::by(&stream);

    stream.write("één ☭\r".as_bytes()).unwrap();

    drawn.until("één ☭");
}

#[test]
fn a_session_has_the_size_of_its_stream() {
    let server = Server::with(&["fix"]);
    let stream = server.stream("fix");
    let _drawn = Drawn::by(&stream);
    // One line is the status line.
    let has = |size: &str| server.says("fix", "#{window_width}x#{window_height}") == size;
    until("it is as big as the stream", || has("100x29"));

    let size = PtySize {
        columns: 120,
        rows: 40,
    };
    stream.resize(size).unwrap();

    until("it is resized", || has("120x39"));
}

#[test]
fn a_stream_that_gives_way_leaves_a_session_as_it_is_next_to_a_client_of_another() {
    let server = Server::with(&["fix", "notes"]);
    let before = server.says("fix", "#{window_width}x#{window_height}");
    let other = server.stream("notes");
    let _other_drawn = Drawn::by(&other);
    until("the other is there", || {
        !server.clients_of("notes").is_empty()
    });

    let stream = server.session("fix").stream(SIZE, Sizing::GivesWay);
    let stream = Arc::new(stream.unwrap());
    let drawn = Drawn::by(&stream);
    stream.write(b"drawn\r").unwrap();
    drawn.until("drawn");

    let after = server.says("fix", "#{window_width}x#{window_height}");
    assert_eq!(after, before);
}

/// The seat of tmux, with a window of the user on `notes`.
struct WithWindow {
    seat: TmuxSeat<Tmux>,
    window: Window,
    server: Server,
}

impl WithWindow {
    /// What tmux says of the window, for `format`.
    fn says(&self, format: &str) -> String {
        let listed = self.server.clients(&format!("#{{client_pid}}\t{format}"));
        let process = format!("{}\t", self.window.0.id());
        let said = listed.iter().find_map(|line| line.strip_prefix(&process));
        said.unwrap().to_owned()
    }
}

impl SeatUnderTest for WithWindow {
    type Seat = TmuxSeat<Tmux>;

    async fn new() -> Self {
        let server = Server::with(&["notes", "main"]);
        Self {
            seat: server.seat(),
            window: server.window("notes"),
            server,
        }
    }

    fn seat(&self) -> &TmuxSeat<Tmux> {
        &self.seat
    }

    fn mine(&self) -> SeatName {
        SeatName::new(self.says("#{client_name}"))
    }

    fn shows(&self) -> TerminalName {
        TerminalName::new(self.says("#{client_session}"))
    }
}

#[tokio::test]
async fn the_seat_of_tmux_keeps_the_contract() {
    check_seat::<WithWindow>().await;
}

#[tokio::test]
async fn a_session_is_shown_in_the_window_of_the_user_and_never_in_a_stream() {
    let server = Server::with(&["fix", "notes", "main"]);
    let window = server.window("notes");
    let stream = server.stream("fix");
    let drawn = Drawn::by(&stream);
    // tmux would take the client that was used last.
    stream.write(b"used last\r").unwrap();
    drawn.until("used last");
    let streams = server.clients_of("fix");

    let main = TerminalName::new("main");
    server.seat().show(&main, Show::LastUsed).await.unwrap();

    assert_eq!(server.clients_of("main"), [window.0.id()]);
    assert_eq!(server.clients_of("fix"), streams);

    drop(window);
    until("the window is closed", || {
        server.clients_of("main").is_empty()
    });
    let shown = server.seat().show(&main, Show::LastUsed).await;
    assert_eq!(shown, Err(SeatError::NobodyThere));
    assert_eq!(server.seat().name().await, Ok(None));
}

#[tokio::test]
async fn a_stream_ends_with_its_session_whose_windows_go_to_the_lobby() {
    let server = Server::with(&["fix", "lobby"]);
    let window = server.window("fix");
    let stream = server.stream("fix");
    let drawn = Drawn::by(&stream);
    drawn.until("fix");

    let (fix, lobby) = (TerminalName::new("fix"), TerminalName::new("lobby"));
    server.seat().move_all(&fix, &lobby).await.unwrap();
    server.session("fix").kill().unwrap();

    assert_eq!(drawn.end(), StreamEnd::SessionEnded);
    assert_eq!(server.clients_of("lobby"), [window.0.id()]);
}

#[test]
fn a_stream_ends_with_its_session_when_tmux_would_show_the_next_one() {
    let server = Server::with(&["fix", "notes"]);
    server.run(&["set-option", "-g", "detach-on-destroy", "off"]);
    let stream = server.stream("fix");
    let drawn = Drawn::by(&stream);
    drawn.until("fix");

    server.session("fix").kill().unwrap();

    assert_eq!(drawn.end(), StreamEnd::SessionEnded);
    until("nobody shows the other", || {
        server.clients_of("notes").is_empty()
    });
}

#[test]
fn a_stream_that_is_sent_to_another_session_ends_and_its_own_goes_on() {
    let server = Server::with(&["fix", "notes"]);
    let stream = server.stream("fix");
    let drawn = Drawn::by(&stream);
    drawn.until("fix");

    // As the list of sessions on `C-b s` does.
    let client = server.says("fix", "#{client_name}");
    server.run(&["switch-client", "-c", &client, "-t", "=notes:"]);

    assert_eq!(drawn.end(), StreamEnd::Detached);
    assert!(server.session("fix").is_alive().unwrap());
}

#[test]
fn a_renamed_session_says_whom_it_was_renamed_for() {
    let server = Server::with(&["fix"]);

    server
        .session("fix")
        .rename(&PtyName::new("komrade/fix/claude"), "a1b2")
        .unwrap();

    let alive = TmuxPtyBackend::new(Arc::clone(&server.tmux))
        .alive()
        .unwrap();
    let found = alive
        .iter()
        .find(|pty| pty.name.as_str() == "komrade/fix/claude");
    let whom = found.expect("it is there").renamed_for.as_deref();
    assert_eq!(whom, Some("a1b2"));
}

#[test]
fn a_session_that_ended_before_its_rename_is_said_to_be_gone() {
    let server = Server::with(&["fix", "login", "notes"]);
    let session = server.session("fix");
    server.run(&["kill-session", "-t", "=fix:"]);

    let gone = session.rename(&PtyName::new("other"), "a1b2").unwrap_err();
    let taken = server
        .session("login")
        .rename(&PtyName::new("notes"), "a1b2")
        .unwrap_err();

    assert!(matches!(*gone, RenameError::NotThere), "{gone}");
    assert!(matches!(*taken, RenameError::Failed(_)), "{taken}");
}

/// Names as somebody may give them, with what tmux reads as a format elsewhere.
const WITH_A_HASH: [&str; 6] = ["fix#Pb", "c#", "a#{pid}b", "a##b", "a#[b", "a##[#P"];

#[test]
fn a_session_starts_in_a_directory_with_a_hash_in_its_name_and_is_called_as_it_is() {
    let server = Server::with(&[]);
    for name in WITH_A_HASH {
        let directory = server.dir.path().join(name);
        std::fs::create_dir(&directory).unwrap();
        let shell = format!("shell-{name}");

        let sessions = server.sessions();
        sessions
            .spawn("cat", &PtyName::new(name), &directory)
            .unwrap();
        sessions
            .spawn_shell(&PtyName::new(&*shell), &directory)
            .unwrap();

        for session in [name, &shell] {
            assert_eq!(server.says(session, "#{session_name}"), session);
            let started_in = server.says(session, "#{pane_start_path}");
            assert_eq!(Path::new(&started_in), directory, "{session}");
        }
    }
}

#[test]
fn a_window_and_a_new_name_with_a_hash_are_taken_as_they_are() {
    let server = Server::with(&["fix"]);
    for name in WITH_A_HASH {
        let directory = server.dir.path().join(name);
        std::fs::create_dir(&directory).unwrap();
        let session = server.session("fix");

        session.run_window(name, "cat", &directory).unwrap();

        let target = format!("=fix:={name}");
        let started_in = Client::with_backend(server.tmux.backend())
            .display_message("#{pane_start_path}")
            .target(&target)
            .execute()
            .unwrap();
        assert_eq!(Path::new(&started_in), directory);
        let renamed = format!("other-{name}");
        session.rename_window(name, &renamed).unwrap();
        let windows = session.windows().unwrap();
        assert!(windows.iter().any(|window| window.name == renamed));

        session.rename(&PtyName::new(name), "a1b2").unwrap();
        assert_eq!(server.says(name, "#{session_name}"), name);
        session.rename(&PtyName::new("fix"), "a1b2").unwrap();
    }
}

#[test]
fn dropping_a_stream_detaches_its_client_and_leaves_the_session_and_no_mark() {
    let server = Server::with(&["fix"]);
    let stream = server.stream("fix");
    until("it is attached", || !server.clients_of("fix").is_empty());

    drop(stream);

    assert!(server.clients_of("fix").is_empty());
    assert!(server.session("fix").is_alive().unwrap());
    assert_eq!(server.says("fix", "#{@komrade_streams}").trim(), "");
}

#[test]
fn marks_are_only_written_over_those_that_were_read() {
    let server = Server::with(&["fix"]);
    let tmux = Client::with_backend(server.tmux.backend());
    let option = "@komrade_streams";
    let holds = || server.says("fix", "#{@komrade_streams}|");
    server.run(&["set-option", "-s", option, " 40  41 "]);

    let swapped = tmux.swap_option(option, " 40 ", "").execute().unwrap();
    assert_eq!(swapped, Swapped::Changed);
    assert_eq!(holds(), " 40  41 |", "another one was marked meanwhile");

    let swapped = tmux.swap_option(option, " 40  41 ", " 41 ").execute();
    assert_eq!(swapped.unwrap(), Swapped::Set);
    assert_eq!(holds(), " 41 |");
    tmux.swap_option(option, " 41 ", "").execute().unwrap();
    assert_eq!(holds(), "|");
}

#[test]
fn streams_that_end_together_leave_no_mark() {
    let server = Server::with(&["fix"]);
    for _ in 0..5 {
        let streams: Vec<_> = (0..4).map(|_| server.stream("fix")).collect();
        until("they are attached", || {
            server.clients_of("fix").len() == streams.len()
        });

        let ends = streams
            .into_iter()
            .map(|it| std::thread::spawn(|| drop(it)));
        for end in ends.collect::<Vec<_>>() {
            end.join().unwrap();
        }

        until("no mark is left", || {
            server.says("fix", "#{@komrade_streams}").trim().is_empty()
        });
    }
}

#[test]
fn a_stream_that_has_no_mark_gets_it_back_while_it_is_drawn() {
    let server = Server::with(&["fix"]);
    let stream = server.stream("fix");
    let _drawn = Drawn::by(&stream);
    let is_marked = || {
        let marks = server.says("fix", "#{@komrade_streams}");
        let clients = server.clients_of("fix");
        !clients.is_empty() && clients.iter().all(|it| marks.contains(&format!(" {it} ")))
    };
    until("it is marked", is_marked);

    // As when tmux had no time to say the process of the client while it was attached.
    server.run(&["set-option", "-s", "@komrade_streams", ""]);
    server.run(&["send-keys", "-t", "=fix:", "x"]);

    until("it is marked again", is_marked);
}

#[test]
fn a_stream_is_detached_promptly_while_somebody_waits_for_what_comes_next() {
    let server = Server::with(&["fix"]);
    let stream = server.stream("fix");
    let drawn = Drawn::by(&stream);
    drawn.until("fix");
    // Nothing is drawn any more, so whoever reads waits.
    while drawn
        .received
        .recv_timeout(Duration::from_millis(500))
        .is_ok()
    {}

    let began = Instant::now();
    stream.detach();

    assert_eq!(drawn.end(), StreamEnd::Detached);
    assert!(began.elapsed() < Duration::from_secs(5));
    until("it is detached", || server.clients_of("fix").is_empty());
}

#[test]
fn a_session_fits_the_window_that_i_am_in_without_a_key_typed_there() {
    let server = Server::with(&["fix"]);
    let has = |size: &str| server.says("fix", "#{window_width}x#{window_height}") == size;
    let bigger = PtySize {
        columns: 120,
        rows: 40,
    };
    // It stands for the terminal window of the user: to tmux a client is a client.
    let window = server.session("fix").stream(bigger, Sizing::Fits);
    let window = Arc::new(window.unwrap());
    let in_window = Drawn::by(&window);
    let hq = server.session("fix").stream(SIZE, Sizing::GivesWay);
    let hq = Arc::new(hq.unwrap());
    let _in_hq = Drawn::by(&hq);

    for (focus_events, typed) in [("off", "one"), ("on", "two"), ("on", "three")] {
        server.run(&["set-option", "-s", "focus-events", focus_events]);
        // From here on tmux has the window as the client that was used last.
        window.write(format!("{typed}\r").as_bytes()).unwrap();
        in_window.until(typed);
        until("it fits the window", || has("120x39"));

        hq.set_sizing(Sizing::Fits).unwrap();
        until("it fits HQ", || has("100x29"));

        hq.set_sizing(Sizing::GivesWay).unwrap();
        until("it fits the window again", || has("120x39"));
    }

    // `cat` would show an escape as `^[`.
    let screen = server.session("fix").screen().unwrap();
    assert!(
        !screen.contains("^["),
        "nothing reached the program: {screen}"
    );
}

#[test]
fn a_program_in_any_window_runs_in_the_session_and_a_shell_that_waits_does_not() {
    let server = Server::with(&["program"]);
    let running = |name: &str| server.session(name).running().unwrap();
    assert_eq!(running("program"), Running::AProgram);

    let new = ["new-session", "-d", "-s", "shell"];
    let made = server.tmux.backend.command(&Line(&new)).status();
    assert!(made.unwrap().success());
    until("the shell waits", || running("shell") == Running::Nothing);

    let behind = ["new-window", "-d", "-t", "=shell:", "cat"];
    let made = server.tmux.backend.command(&Line(&behind)).status();
    assert!(made.unwrap().success());
    until("`cat` runs", || running("shell") == Running::AProgram);
}

#[test]
fn whether_the_size_counts_can_be_said_as_soon_as_a_stream_is_open() {
    let server = Server::with(&["fix", "notes"]);
    let other = server.stream("notes");
    let _in_other = Drawn::by(&other);
    until("the other is there", || {
        !server.clients_of("notes").is_empty()
    });

    let stream = server
        .session("fix")
        .stream(SIZE, Sizing::GivesWay)
        .unwrap();
    stream.set_sizing(Sizing::Fits).unwrap();

    let has = |size: &str| server.says("fix", "#{window_width}x#{window_height}") == size;
    until("it fits", || has("100x29"));
}

#[test]
fn a_stream_that_is_detached_with_its_parent_does_not_stop_the_daemon() {
    let server = Server::with(&["fix"]);
    let stream = server.stream("fix");
    let drawn = Drawn::by(&stream);
    drawn.until("fix");

    // The parent of the client is sent a `SIGHUP`, which would end this test.
    server.run(&["detach-client", "-P", "-s", "=fix:"]);

    assert_eq!(drawn.end(), StreamEnd::Detached);
}

#[test]
fn a_stream_whose_client_is_suspended_ends() {
    let server = Server::with(&["fix"]);
    // tmux takes keys that come within a millisecond of each other for a paste, in which no key is bound. It counts from
    // when the client connected, so the first two may already be one, and `C-z` would go to `cat`.
    server.run(&["set-option", "-g", "assume-paste-time", "0"]);
    let stream = server.stream("fix");
    let drawn = Drawn::by(&stream);
    drawn.until("fix");

    // C-b C-z.
    stream.write(b"\x02\x1a").unwrap();

    assert_eq!(drawn.end(), StreamEnd::Detached);
    assert!(server.session("fix").is_alive().unwrap());
}

/// The socket of the server that [`stands_for_a_daemon`] opens a stream on.
const DAEMON_SOCKET: &str = "KOMRADE_TEST_DAEMON_SOCKET";

/// No test of its own: the next one runs it in a process that it kills. It does nothing in any other.
#[test]
fn stands_for_a_daemon() {
    let Some(socket) = std::env::var_os(DAEMON_SOCKET) else {
        return;
    };
    let sessions = TmuxPtyBackend::new(Tmux::on(Path::new(&socket)));
    let session = sessions.connect(&PtyName::new("fix")).unwrap();
    let stream = session.stream(SIZE, Sizing::Fits).unwrap();
    while let Streamed::Bytes(_) = stream.next() {}
}

#[test]
fn a_client_goes_when_the_daemon_is_killed() {
    let server = Server::with(&["fix"]);
    let mut daemon = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "stands_for_a_daemon"])
        .env(DAEMON_SOCKET, server.dir.path().join("tmux"))
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    until("it is attached", || !server.clients_of("fix").is_empty());

    daemon.kill().unwrap();
    daemon.wait().unwrap();

    until("the client is gone", || server.clients_of("fix").is_empty());
    assert!(server.session("fix").is_alive().unwrap());
}

fn signal(process: u32, signal: Signal) {
    let process = Pid::from_raw(process.try_into().unwrap()).unwrap();
    kill_process(process, signal).unwrap();
}

#[test]
fn a_server_that_hangs_is_waited_for_and_one_that_died_so_is_replaced() {
    let server = Server::with(&["fix"]);
    let process = server.says("fix", "#{pid}").trim().parse().unwrap();
    let within = Duration::from_millis(500);
    let tmux = Tmux::that_answers_within(within, &server.dir.path().join("tmux"));
    let sessions = TmuxPtyBackend::new(tmux);
    let names = || sessions.alive().map(|all| all.len());
    let start = |name: &str| sessions.spawn("cat", &PtyName::new(name), server.dir.path());

    signal(process, Signal::STOP);
    assert!(names().is_err(), "it is not known which there are");
    assert!(start("late").is_err());
    signal(process, Signal::CONT);
    until("the server answers again", || matches!(names(), Ok(1)));

    signal(process, Signal::STOP);
    assert!(names().is_err());
    signal(process, Signal::KILL);
    until("no server is there any more", || matches!(names(), Ok(0)));
    start("after").unwrap();
    until("the new one has the session", || matches!(names(), Ok(1)));
}

#[test]
fn a_question_over_a_client_that_shows_another_popup_has_no_answer() {
    let server = Server::with(&["fix"]);
    let stream = server.stream("fix");
    let _drawn = Drawn::by(&stream);
    until("the client is there", || {
        !server.clients_of("fix").is_empty()
    });
    let ask = |program: &str| {
        let question = Question {
            title: "ask".to_owned(),
            program: program.to_owned(),
            rows: 10,
        };
        let runtime = tokio::runtime::Builder::new_current_thread().build();
        let (seat, fix) = (server.seat(), TerminalName::new("fix"));
        runtime.unwrap().block_on(seat.ask(&fix, &question))
    };
    let (open, asked) = (
        server.dir.path().join("open"),
        server.dir.path().join("asked"),
    );
    let waits = format!(
        "touch '{}'; read answer; exit {}",
        open.display(),
        QuestionAnswer::NO
    );
    let says_yes = format!("touch '{}'; exit {}", asked.display(), QuestionAnswer::YES);

    std::thread::scope(|scope| {
        let first = scope.spawn(|| ask(&waits));
        until("the first popup is open", || open.exists());

        let second = ask(&says_yes);
        let was_asked = asked.exists();
        stream.write(b"\r").unwrap();

        assert_eq!(first.join().unwrap().unwrap(), QuestionAnswer::No);
        assert_eq!(second.unwrap(), QuestionAnswer::NotAnswered);
        assert!(!was_asked);
    });

    assert_eq!(ask(&says_yes).unwrap(), QuestionAnswer::Yes);
}

/// A shell of which tmux starts one in each new pane, with a slow configuration of its own in `home`.
struct MyShell {
    program: String,
    home: std::path::PathBuf,
    server: Server,
}

/// What tmux is told of the shell of a new pane.
#[derive(Debug, Clone, Copy)]
enum Told {
    DefaultShell,
    /// `default-command` too, as the same shell. fish waits then for a shell that it starts.
    DefaultCommandToo,
}

impl MyShell {
    /// `None` when `shell` is not on this machine. CI has them all.
    fn new(shell: &str, told: Told) -> Option<Self> {
        let paths = std::env::var_os("PATH").unwrap_or_default();
        let found = std::env::split_paths(&paths).map(|directory| directory.join(shell));
        let Some(program) = found.into_iter().find(|file| file.is_file()) else {
            assert!(std::env::var_os("CI").is_none(), "`{shell}` is not there");
            return None;
        };
        let program = program.to_string_lossy().into_owned();
        let server = Server::with(&["other"]);
        let home = server.dir.path().join("home");
        let posix = "sleep 1\nexport CONFIGURED=yes\n";
        let files: &[(&str, String)] = match shell {
            "bash" => &[(
                ".bash_profile",
                format!("{posix}hook() {{ export HOOKED=yes; }}\nPROMPT_COMMAND=hook\n"),
            ), (".bashrc", ". ~/.bash_profile\n".to_owned())],
            "zsh" => &[(
                ".zshrc",
                format!("{posix}hook() {{ export HOOKED=yes; }}\nprecmd_functions=(hook)\n"),
            )],
            "fish" => &[(
                ".config/fish/config.fish",
                "sleep 1\nset -gx CONFIGURED yes\nfunction hook --on-event fish_prompt\nset -gx HOOKED yes\nend\n"
                    .to_owned(),
            )],
            other => panic!("{other} is not tried"),
        };
        for (file, text) in files {
            let file = home.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let at_home = home.to_str().unwrap();
        // Ubuntu's own configuration of zsh may ask about the owners of its files.
        for (name, value) in [
            ("HOME", at_home),
            ("ZDOTDIR", at_home),
            ("skip_global_compinit", "1"),
        ] {
            server.run(&["set-environment", "-g", name, value]);
        }
        server.run(&["set-option", "-g", "default-shell", &program]);
        match told {
            Told::DefaultShell => {}
            Told::DefaultCommandToo => {
                server.run(&["set-option", "-g", "default-command", &program]);
            }
        }
        Some(Self {
            program,
            home,
            server,
        })
    }

    /// Its configuration does `line` too, as the last thing.
    fn configured(&self, line: &str) {
        use std::io::Write as _;

        for file in [".bash_profile", ".zshrc", ".config/fish/config.fish"] {
            let mut opened = std::fs::OpenOptions::new();
            if let Ok(mut file) = opened.append(true).open(self.home.join(file)) {
                writeln!(file, "{line}").unwrap();
            }
        }
    }

    fn runs_first(&self, line: &str) {
        let name = PtyName::new("shell");
        let sessions = self.server.sessions();
        sessions.spawn_shell_after(line, &name, &self.home).unwrap();
    }

    fn press(&self, keys: &[&str]) {
        let keys = [&["send-keys", "-t", "=shell:"], keys].concat();
        self.server.run(&keys);
    }

    fn has(&self, file: &str) -> bool {
        self.home.join(file).exists()
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.home.join(file)).unwrap_or_default()
    }

    /// Waits until the shell that follows takes what I type.
    #[track_caller]
    fn takes_my_keys(&self) {
        until("i type in the shell that follows", || {
            self.press(&["touch after", "Enter"]);
            self.has("after")
        });
    }
}

/// Each shell with each of what tmux can be told of it.
fn my_shells() -> impl Iterator<Item = MyShell> {
    let shells = ["bash", "zsh", "fish"].into_iter();
    let told = [Told::DefaultShell, Told::DefaultCommandToo];
    shells.flat_map(move |shell| {
        told.into_iter()
            .filter_map(move |told| MyShell::new(shell, told))
    })
}

#[test]
fn a_line_runs_first_with_the_environment_of_my_shell_whatever_i_type_meanwhile_and_my_shell_follows()
 {
    for shell in my_shells() {
        shell.runs_first("echo \"$CONFIGURED $HOOKED it's #1\" > ran; cat > typed");
        shell.press(&["hello", "Enter"]);

        until("the line runs", || shell.has("typed"));
        assert_eq!(shell.read("ran"), "yes yes it's #1\n", "{}", shell.program);
        until("it gets what i typed", || shell.read("typed") == "hello\n");

        shell.press(&["C-c"]);
        shell.takes_my_keys();
    }
}

#[test]
fn a_program_that_i_stop_comes_back_and_the_pane_is_never_without_it() {
    for shell in my_shells() {
        // The `cat` of macOS ends with an error when it is stopped while it reads.
        shell.runs_first("touch ran; perl -pe 'BEGIN { $| = 1 }' > typed");
        until("the line runs", || shell.has("typed"));

        for line in ["one", "two"] {
            shell.press(&["C-z"]);
            until("it is back", || {
                shell.press(&[line, "Enter"]);
                shell.read("typed").contains(line)
            });
        }

        shell.press(&["C-c"]);
        shell.takes_my_keys();
    }
}

#[test]
fn a_program_that_stops_itself_comes_back_next_to_a_job_in_the_background() {
    for shell in my_shells() {
        shell.configured("sleep 60 &");
        shell.runs_first("sh -c 'kill -STOP $$; touch back; cat > typed'");
        until("it is back", || shell.has("back"));

        shell.press(&["hello", "Enter"]);
        until("it gets what i type", || shell.read("typed") == "hello\n");

        shell.press(&["C-c"]);
        shell.takes_my_keys();
    }
}

#[test]
fn my_shell_follows_whatever_job_is_left_in_the_background() {
    for (configured, line) in [
        ("sleep 60 &", "touch ran"),
        ("true &", "sleep 1; touch ran"),
        ("", "sh -c 'sleep 4; touch kept' & touch ran"),
    ] {
        for shell in my_shells() {
            shell.configured(configured);
            shell.runs_first(line);
            until("the line runs", || shell.has("ran"));
            shell.takes_my_keys();
            if line.contains("kept") {
                until(&format!("the job goes on in {}", shell.program), || {
                    shell.has("kept")
                });
            }
        }
    }
}

#[test]
fn a_line_as_long_as_a_command_may_be_runs() {
    for shell in my_shells() {
        // `CommandLine::LONGEST` of `komrade_sessions_api`.
        let line = format!("{:<15000}", "touch ran; true");
        shell.runs_first(&line.replace("  ", " x"));
        until("the line runs", || shell.has("ran"));
    }
}

#[test]
fn a_line_that_fails_leaves_my_shell() {
    for line in ["no-such-program-of-mine", "exit 3", "echo 'not closed"] {
        for shell in my_shells() {
            shell.runs_first(line);
            shell.takes_my_keys();
        }
    }
}

#[test]
fn a_directory_with_line_breaks_takes_no_session_out_of_the_list() {
    let server = Server::with(&["fix"]);
    for (name, directory) in [
        ("one", "a\nb"),
        ("empty", "a\n\nb"),
        ("ends", "a\n\n"),
        ("tab", "a\t\nb"),
    ] {
        let directory = server.dir.path().join(directory);
        std::fs::create_dir(&directory).unwrap();
        let directory = directory.to_str().unwrap();
        server.run(&["new-session", "-d", "-s", name, "-c", directory, "cat"]);
    }

    let alive = server.sessions().alive().unwrap();

    let names: Vec<_> = alive.iter().map(|it| it.name.as_str()).collect();
    for name in ["empty", "ends", "fix", "one"] {
        assert!(names.contains(&name), "{name}: {names:?}");
    }
}

#[test]
fn a_line_runs_in_the_session_until_it_ends_and_my_shell_that_follows_is_nothing() {
    for shell in my_shells() {
        shell.runs_first("touch runs; cat");
        until("the line runs", || shell.has("runs"));
        let session = shell.server.session("shell");
        let what = &shell.program;
        assert_eq!(session.running().unwrap(), Running::AProgram, "{what}");

        shell.press(&["C-d"]);
        shell.takes_my_keys();
        until(&format!("{what} waits"), || {
            session.running().unwrap() == Running::Nothing
        });
    }
}

#[test]
fn what_a_line_leaves_in_the_background_runs_in_the_session() {
    for shell in my_shells() {
        shell.runs_first("sleep 30 &");
        // The shell of the line is gone by then, and the job has another parent.
        shell.takes_my_keys();
        let session = shell.server.session("shell");
        for _ in 0..5 {
            assert_eq!(
                session.running().unwrap(),
                Running::AProgram,
                "{}",
                shell.program
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
