//! Attaching to a terminal as a stream, over a PTY backend and in memory.

mod common;

use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use common::{TempRepo, TestContext};
use komrade_machine::StartSessionOpts;
use komrade_machine::attached::AttachedPty;
use komrade_machine::client::Client;
use komrade_pty::{MockPtyBackend, MockPtyCall, PtyName, PtySize, StreamEnd};
use komrade_session::{
    AttachEnd, AttachTerminalError, AttachedTerminal, FromTerminal, MemoryTerminals, Sizing,
    TerminalCall, TerminalName, TerminalSize, Terminals, TypeBytesError,
};

const SIZE: TerminalSize = TerminalSize {
    columns: 100,
    rows: 30,
};

/// A client with one session whose terminal runs, and the name of that.
async fn with_a_terminal(repo: &TempRepo) -> (Client<TestContext>, PtyName) {
    let client = repo.client().build();
    let opts = StartSessionOpts::default();
    client.start_session("fix the login", opts).await.unwrap();
    let name = pty(&client).spawns()[0].clone();
    (client, name)
}

fn pty(client: &Client<TestContext>) -> &MockPtyBackend {
    client.pty().unwrap()
}

async fn attach(client: &Client<TestContext>, name: &PtyName) -> AttachedPty {
    let name = TerminalName::new(name.as_str());
    client
        .attach_terminal(&name, SIZE, Sizing::GivesWay)
        .await
        .unwrap()
}

/// Waits until the threads of an attached terminal brought it to this.
async fn until(is_so: impl Fn() -> bool) {
    let looked = async {
        while !is_so() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let seen = tokio::time::timeout(Duration::from_secs(20), looked).await;
    seen.expect("it does not come to that");
}

#[tokio::test]
async fn what_a_terminal_draws_comes_out_and_what_is_typed_goes_in() {
    let repo = TempRepo::new();
    let (client, name) = with_a_terminal(&repo).await;
    let attached = attach(&client, &name).await;

    pty(&client).print(&name, b"$ ");
    assert_eq!(attached.next().await, FromTerminal::Bytes(b"$ ".to_vec()));
    attached.type_bytes(b"ls\r".to_vec()).await.unwrap();
    let smaller = TerminalSize {
        columns: 80,
        rows: 24,
    };
    attached.resize(smaller).await.unwrap();
    attached.set_sizing(Sizing::Fits).await.unwrap();

    let opened = MockPtyCall::Stream {
        name: name.clone(),
        size: PtySize {
            columns: 100,
            rows: 30,
        },
        sizing: komrade_pty::Sizing::GivesWay,
    };
    let typed = MockPtyCall::WriteStream {
        name: name.clone(),
        bytes: b"ls\r".to_vec(),
    };
    let resized = MockPtyCall::ResizeStream {
        name: name.clone(),
        size: PtySize {
            columns: 80,
            rows: 24,
        },
    };
    let calls = pty(&client).calls();
    let sizing = MockPtyCall::SetSizing {
        name: name.clone(),
        sizing: komrade_pty::Sizing::Fits,
    };
    let at = |call: &MockPtyCall| calls.iter().position(|c| c == call).unwrap();
    assert!(at(&typed) < at(&sizing), "after what was typed before");
    for call in [opened, typed, resized] {
        until(|| pty(&client).calls().contains(&call)).await;
    }
}

#[tokio::test]
async fn a_reader_who_is_slow_holds_the_terminal_back_and_loses_nothing() {
    let repo = TempRepo::new();
    let (client, name) = with_a_terminal(&repo).await;
    let attached = attach(&client, &name).await;

    let printed: Vec<Vec<u8>> = (0..100u8).map(|n| vec![n]).collect();
    for bytes in &printed {
        pty(&client).print(&name, bytes);
    }
    // One chunk waits to be read, and the thread holds the next one.
    until(|| pty(&client).waiting_in_streams(&name) <= 98).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(pty(&client).waiting_in_streams(&name), 98);

    for bytes in printed {
        assert_eq!(attached.next().await, FromTerminal::Bytes(bytes));
    }
}

#[tokio::test]
async fn waiting_for_what_comes_next_can_be_given_up() {
    let repo = TempRepo::new();
    let (client, name) = with_a_terminal(&repo).await;
    let attached = attach(&client, &name).await;

    let soon = Duration::from_millis(20);
    let given_up = tokio::time::timeout(soon, attached.next()).await;
    assert!(given_up.is_err());
    // It is typed in while somebody waits.
    let mut next = pin!(attached.next());
    let waits = tokio::time::timeout(soon, &mut next).await;
    assert!(waits.is_err());
    attached.type_bytes(b"ls".to_vec()).await.unwrap();
    pty(&client).print(&name, b"ls");

    assert_eq!(next.await, FromTerminal::Bytes(b"ls".to_vec()));
}

#[tokio::test]
async fn it_says_each_time_why_it_ended() {
    let repo = TempRepo::new();
    let (client, name) = with_a_terminal(&repo).await;
    let detached = attach(&client, &name).await;
    pty(&client).end_streams(&name, StreamEnd::Detached);
    let ended = attach(&client, &name).await;
    pty(&client).mark_dead(&name);

    for (attached, end) in [
        (detached, AttachEnd::Detached),
        (ended, AttachEnd::TerminalEnded),
    ] {
        for _ in 0..2 {
            assert_eq!(attached.next().await, FromTerminal::Ended(end.clone()));
        }
        assert_eq!(
            attached.type_bytes(b"ls".to_vec()).await,
            Err(TypeBytesError)
        );
        assert_eq!(attached.resize(SIZE).await, Ok(()));
        assert_eq!(attached.set_sizing(Sizing::Fits).await, Ok(()));
    }
}

#[tokio::test]
async fn dropping_it_detaches_and_ends_no_session() {
    let repo = TempRepo::new();
    let (client, name) = with_a_terminal(&repo).await;
    let attached = attach(&client, &name).await;
    pty(&client).print(&name, b"one");
    pty(&client).print(&name, b"two");
    pty(&client).print(&name, b"three");
    assert_eq!(pty(&client).open_streams(&name), 1);

    drop(attached);

    assert_eq!(pty(&client).open_streams(&name), 0);
    let calls = pty(&client).calls();
    assert!(!calls.contains(&MockPtyCall::Kill { name }));
}

#[tokio::test]
async fn dropping_both_halves_detaches_while_one_waits_for_what_comes_next() {
    let repo = TempRepo::new();
    let (client, name) = with_a_terminal(&repo).await;
    let input = Arc::new(attach(&client, &name).await);
    let output = Arc::clone(&input);
    let reads = tokio::spawn(async move { output.next().await });
    // Two are held: by the input, and by the task that waits.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!reads.is_finished());

    drop(input);
    assert_eq!(pty(&client).open_streams(&name), 1, "one half is held");
    reads.abort();
    assert!(reads.await.unwrap_err().is_cancelled());

    assert_eq!(pty(&client).open_streams(&name), 0);
}

#[tokio::test]
async fn a_terminal_that_is_not_there_is_not_attached_to() {
    let repo = TempRepo::new();
    let name = TerminalName::new("nothing");
    let not_there = AttachTerminalError::NotThere { name: name.clone() };

    let client = repo.client().build();
    let refused = client.attach_terminal(&name, SIZE, Sizing::Fits).await;
    assert_eq!(refused.unwrap_err(), not_there);

    let memory = MemoryTerminals::new();
    let refused = memory.attach(&name, SIZE, Sizing::Fits).await;
    assert_eq!(refused.unwrap_err(), not_there);
}

#[tokio::test]
async fn a_terminal_in_memory_shows_what_is_typed_and_ends_with_everyone_attached() {
    let fix = TerminalName::new("fix");
    let terminals = MemoryTerminals::with_live([("fix", "/work/fix")]);
    let one = terminals.attach(&fix, SIZE, Sizing::Fits).await.unwrap();
    let other = terminals.attach(&fix, SIZE, Sizing::Fits).await.unwrap();
    assert!(terminals.live().await.unwrap()[&fix].attached);

    // Whoever waits already is told.
    let (next, typed) = tokio::join!(one.next(), other.type_bytes(b"ls".to_vec()));
    assert_eq!(typed, Ok(()));
    assert_eq!(next, FromTerminal::Bytes(b"ls".to_vec()));
    drop(other);
    assert_eq!(terminals.attached_to(&fix), 1);

    terminals.end(&fix).await.unwrap();

    assert_eq!(
        one.next().await,
        FromTerminal::Ended(AttachEnd::TerminalEnded)
    );
    assert_eq!(one.type_bytes(b"ls".to_vec()).await, Err(TypeBytesError));
    let typed = TerminalCall::Type {
        name: fix,
        bytes: b"ls".to_vec(),
    };
    assert!(terminals.calls().contains(&typed));
}

#[tokio::test]
async fn a_terminal_in_memory_goes_on_when_everyone_is_detached() {
    let fix = TerminalName::new("fix");
    let terminals = MemoryTerminals::with_live([("fix", "/work/fix")]);
    let attached = terminals.attach(&fix, SIZE, Sizing::Fits).await.unwrap();
    terminals.print(&fix, b"$ ");

    terminals.detach_all(&fix);

    assert_eq!(attached.next().await, FromTerminal::Bytes(b"$ ".to_vec()));
    assert_eq!(
        attached.next().await,
        FromTerminal::Ended(AttachEnd::Detached)
    );
    let live = terminals.live().await.unwrap();
    assert!(!live[&fix].attached);
}
