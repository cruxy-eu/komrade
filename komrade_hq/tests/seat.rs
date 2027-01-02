//! The seat of the one app that is open for a daemon, between real processes and with no window.
//!
//! The other process is this test binary again, which runs [`the_other_process`] alone.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use komrade_hq::one_window::{Build, Found};
use komrade_hq::seat::{Place, SeatConfiguration, SeatFiles, one_path, take};
use tempfile::TempDir;

/// Where the seat is that the other process asks for.
const DIRECTORY: &str = "KOMRADE_HQ_TEST_SEAT";

fn files(directory: &Path) -> SeatFiles {
    SeatFiles {
        lock: directory.join("run/hq.lock"),
        socket: directory.join("run/hq.sock"),
    }
}

fn build(name: &str) -> Build {
    Build::said(name)
}

/// Patient enough for a machine that builds something else at the same time.
fn patient() -> SeatConfiguration {
    SeatConfiguration {
        answers_within: Duration::from_secs(20),
        ..SeatConfiguration::default()
    }
}

fn asked_for(directory: &Path, name: &str) -> Place {
    take(files(directory), build(name), &patient()).unwrap()
}

#[test]
#[ignore = "the other process of the tests here"]
fn the_other_process() {
    let Some(directory) = std::env::var_os(DIRECTORY) else {
        return;
    };
    match asked_for(Path::new(&directory), "the other one") {
        Place::Mine(seat) => {
            println!("\nit has the seat");
            seat.hear(|asked| {
                println!("\nit shows its window");
                asked.is_shown();
            })
            .unwrap();
            // It is ended from outside, and ends by itself when that is forgotten.
            std::thread::sleep(Duration::from_secs(60));
        }
        Place::Taken(found) => println!("\nit found {found:?}"),
    }
}

/// Another process that asks for the seat. It is killed with this.
struct Other {
    process: Child,
    says: BufReader<ChildStdout>,
}

impl Other {
    fn start(directory: &Path) -> Self {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "the_other_process", "--nocapture"])
            .env(DIRECTORY, directory)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let says = BufReader::new(process.stdout.take().unwrap());
        Self { process, says }
    }

    /// The next thing that it says of the seat.
    fn said(&mut self) -> String {
        let lines = self.says.by_ref().lines();
        let mut lines = lines.map(|line| line.unwrap());
        lines
            .find(|line| line.starts_with("it "))
            .expect("it says something before it ends")
    }

    /// As `kill -9` ends it.
    fn kill(&mut self) {
        self.process.kill().unwrap();
        self.process.wait().unwrap();
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
fn the_app_that_is_open_comes_to_the_front_and_says_which_build_it_is() {
    let directory = TempDir::new().unwrap();
    let mut other = Other::start(directory.path());
    assert_eq!(other.said(), "it has the seat");

    for _ in 0..2 {
        let place = asked_for(directory.path(), "mine");

        let Place::Taken(found) = place else {
            panic!("the seat is taken");
        };
        assert_eq!(found, Found::Shown(build("the other one")));
        assert_eq!(other.said(), "it shows its window");
    }
}

#[test]
fn the_seat_of_an_app_that_was_killed_is_free_with_nothing_to_clean_up() {
    let directory = TempDir::new().unwrap();
    let mut other = Other::start(directory.path());
    assert_eq!(other.said(), "it has the seat");
    other.kill();
    assert!(files(directory.path()).socket.exists(), "it left that");

    let place = asked_for(directory.path(), "mine");

    assert!(matches!(place, Place::Mine(_)), "{place:?}");
}

#[test]
fn of_two_that_start_at_the_same_moment_one_has_the_seat() {
    let directory = TempDir::new().unwrap();
    let mut both = [(); 2].map(|()| Other::start(directory.path()));

    let mut said = both.each_mut().map(Other::said);

    said.sort();
    let found = Found::Shown(build("the other one"));
    assert_eq!(
        said,
        [format!("it found {found:?}"), "it has the seat".to_owned()]
    );
}

#[test]
fn an_app_that_does_not_answer_keeps_nobody_waiting() {
    let directory = TempDir::new().unwrap();
    let hangs = asked_for(directory.path(), "the one that hangs");
    let quick = SeatConfiguration {
        answers_within: Duration::from_millis(300),
        ..SeatConfiguration::default()
    };
    let asks = || {
        let before = Instant::now();
        let place = take(files(directory.path()), build("mine"), &quick).unwrap();
        assert!(before.elapsed() < Duration::from_secs(10));
        place
    };

    // It accepts nothing, and then it is not even there to connect to.
    let with_a_socket = asks();
    std::fs::remove_file(files(directory.path()).socket).unwrap();
    let without_one = asks();

    for place in [with_a_socket, without_one] {
        assert!(matches!(place, Place::Taken(Found::Silent)), "{place:?}");
    }
    drop(hangs);
    assert!(
        matches!(asks(), Place::Mine(_)),
        "it is free once that is gone"
    );
}

#[test]
fn one_that_connects_and_asks_nothing_is_passed_over() {
    let directory = TempDir::new().unwrap();
    let Place::Mine(seat) = asked_for(directory.path(), "the open one") else {
        panic!("it is free");
    };
    seat.hear(|asked| asked.is_shown()).unwrap();
    let socket = files(directory.path()).socket;
    let _says_nothing = UnixStream::connect(&socket).unwrap();
    writeln!(UnixStream::connect(&socket).unwrap(), "something else").unwrap();

    let place = asked_for(directory.path(), "mine");

    let Place::Taken(found) = place else {
        panic!("the seat is taken");
    };
    assert_eq!(found, Found::Shown(build("the open one")));
}

#[test]
fn a_socket_has_one_path_however_it_is_written() {
    let directory = TempDir::new().unwrap();
    let real = directory.path().canonicalize().unwrap();
    std::fs::create_dir(real.join("run")).unwrap();
    std::os::unix::fs::symlink(real.join("run"), real.join("link")).unwrap();
    let expected = real.join("run/daemon.sock");

    assert_eq!(one_path(&real.join("run/daemon.sock")), expected);
    assert_eq!(one_path(&real.join("link/daemon.sock")), expected);
    assert_eq!(one_path(&real.join("link/../run/daemon.sock")), expected);
    let nowhere = Path::new("/no/such/directory/daemon.sock");
    assert_eq!(one_path(nowhere), nowhere);
}
