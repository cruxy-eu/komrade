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
    Pty, PtyBackend, PtyName, PtySize, PtyStream, RenameError, Sizing, StreamEnd, Streamed,
    TypeError,
};
use komrade_session::{
    Question, QuestionAnswer, Seat as _, SeatError, SeatName, Show, Sits, TerminalName,
};
use komrade_session_conformance::{SeatUnderTest, check_seat};
use komrade_tmux::client::{
    Args, Backend, Client, CmdBuilder, Execute, Hangs, Operations, RawBackend,
};
use komrade_tmux::{Context, TmuxEnvironment, TmuxPty, TmuxPtyBackend, TmuxSeat, TmuxStream};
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

    /// The options of its status line that `session` has of its own.
    fn status_of(&self, session: &str) -> Vec<String> {
        let own = Client::with_backend(self.tmux.backend())
            .show_options()
            .target(&format!("={session}:"))
            .execute()
            .unwrap();
        let mut lines = own.lines;
        lines.retain(|line| line.starts_with("status"));
        lines
    }

    fn says(&self, session: &str, format: &str) -> String {
        Client::with_backend(self.tmux.backend())
            .display_message(format)
            .target(&format!("={session}:"))
            .execute()
            .unwrap()
    }

    /// The process of each client that shows `session`.
    fn clients_of(&self, session: &str) -> Vec<u32> {
        let listed = Client::with_backend(self.tmux.backend())
            .list_clients()
            .format("#{client_session} #{client_pid}")
            .execute()
            .unwrap();
        let shown = listed.iter().filter_map(|line| line.split_once(' '));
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
fn until(what: &str, is_so: impl Fn() -> bool) {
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
        let listed = Client::with_backend(self.server.tmux.backend())
            .list_clients()
            .format(&format!("#{{client_pid}} {format}"))
            .execute()
            .unwrap();
        let process = format!("{} ", self.window.0.id());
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

/// Runs `shell` with a configuration of its own in `home`, which takes a second and may set the keys of vi.
fn slow_shell(shell: &str, vi: Option<&str>, home: &Path) -> String {
    let (file, start) = match shell {
        "bash" => (".bashrc", "bash --rcfile \"$HOME/.bashrc\" -i"),
        "zsh" => (".zshrc", "zsh -i"),
        "fish" => (".config/fish/config.fish", "fish -i"),
        other => panic!("{other} is not tried"),
    };
    let file = home.join(file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let configuration = format!("sleep 1\n{}\n", vi.unwrap_or_default());
    std::fs::write(file, configuration).unwrap();
    // Ubuntu's own configuration of zsh may ask about the owners of its files.
    let home = home.display();
    format!(
        "HOME='{home}' ZDOTDIR='{home}' skip_global_compinit=1; export HOME ZDOTDIR skip_global_compinit; exec {start}"
    )
}

#[test]
fn what_i_type_while_a_shell_starts_is_not_in_front_of_the_line_that_is_typed_for_me() {
    let vi = [
        ("bash", "set -o vi"),
        ("zsh", "bindkey -v"),
        ("fish", "fish_vi_key_bindings"),
    ];
    for (shell, keys_of_vi) in vi {
        if Command::new(shell).arg("--version").output().is_err() {
            assert!(std::env::var_os("CI").is_none(), "`{shell}` is not there");
            continue;
        }
        for vi in [None, Some(keys_of_vi)] {
            let server = Server::with(&["other"]);
            let home = server.dir.path().join("home");
            let start = slow_shell(shell, vi, &home);
            let name = PtyName::new("shell");
            let pty = server.sessions().spawn(&start, &name, &home).unwrap();
            let is_there = |file: &str| home.join(file).exists();
            let i_type = |keys: &[&str]| {
                server.run(&[&["send-keys", "-t", "=shell:"], keys].concat());
            };

            // tmux lets the keys in by itself after 15 seconds, so none is typed near that.
            let i_type_until = Instant::now() + Duration::from_secs(10);
            pty.keep_keys_out("it starts").unwrap();
            let status = server.status_of("shell").join("\n");
            assert!(status.contains("it starts"), "{status}");
            assert_eq!(server.says("shell", "#{pane_input_off}").trim(), "1");
            i_type(&["touch wrong "]);
            i_type(&["Escape"]);
            until("the line is typed", || {
                if Instant::now() < i_type_until {
                    i_type(&["touch wrong "]);
                }
                match pty.type_line("touch right") {
                    Ok(()) => true,
                    Err(error) if matches!(*error, TypeError::NotReady) => false,
                    Err(error) => panic!("{shell}: {error}"),
                }
            });

            assert!(server.status_of("shell").is_empty());
            until("the line runs", || is_there("right"));
            assert!(!is_there("wrong"), "{shell}, {vi:?}");
            assert_eq!(server.says("shell", "#{pane_input_off}").trim(), "0");
            // What the line ran is over, and the shell takes my keys.
            until("i type again", || {
                i_type(&["touch after", "Enter"]);
                is_there("after")
            });
        }
    }
}

#[test]
fn keys_that_nobody_lets_in_again_come_in_by_themselves() {
    let server = Server::with(&["fix", "gone"]);
    let gone = server.session("gone");
    let session = server.session("fix");
    // tmux may take it for the client of whoever keeps them out, and it closes before they come in.
    let window = server.window("fix");

    gone.keep_keys_out("it starts").unwrap();
    session.keep_keys_out("it starts").unwrap();
    gone.kill().unwrap();
    drop(window);

    let is_off = || server.says("fix", "#{pane_input_off}").trim() == "1";
    assert!(is_off());
    until("tmux lets them in", || !is_off());
    until("it says so no more", || server.status_of("fix").is_empty());
}

#[test]
fn a_status_line_that_a_session_has_of_its_own_stays() {
    let server = Server::with(&["fix"]);
    server.run(&["set-option", "-t", "=fix:", "status", "off"]);
    let session = server.session("fix");

    session.keep_keys_out("it starts").unwrap();
    assert_eq!(server.status_of("fix"), ["status off"]);
    session.let_keys_in().unwrap();
    assert_eq!(server.status_of("fix"), ["status off"]);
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
