//! The shell, driven as the app drives it: what happens to the window and its streams in, effects out.

use komrade_hq_shell::{
    Connection, Focus, Refusal, Screen, Shell, ShellEffect, ShellInput, Stream, Timestamp,
};

fn morning() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn noon() -> Timestamp {
    "2026-01-01T12:00:00Z".parse().unwrap()
}

/// A shell whose inbox is live since the morning.
fn live() -> Shell {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Heard(Stream::Inbox), morning());
    shell
}

#[test]
fn a_window_that_opens_follows_the_inbox_and_heard_nothing_yet() {
    let mut shell = Shell::new();

    let effects = shell.handle(ShellInput::WindowOpened, morning());

    assert_eq!(effects, [ShellEffect::Follow(Stream::Inbox)]);
    assert_eq!(shell.connection(Stream::Inbox), Connection::Connecting);
    assert_eq!(shell.heard_at(Stream::Inbox), None);
    assert_eq!(shell.front(), Screen::Review);
    assert_eq!(shell.focus(), Focus::Commands);
}

#[test]
fn a_message_makes_its_stream_live_as_of_the_moment_it_came() {
    let mut shell = live();
    assert_eq!(shell.connection(Stream::Inbox), Connection::Live);
    assert_eq!(shell.heard_at(Stream::Inbox), Some(morning()));

    let effects = shell.handle(ShellInput::Heard(Stream::Inbox), noon());

    assert_eq!(effects, []);
    assert_eq!(shell.heard_at(Stream::Inbox), Some(noon()));
}

#[test]
fn a_stream_that_does_not_open_says_why_and_is_as_old_as_its_last_message() {
    let mut shell = live();

    let ended = shell.handle(ShellInput::Ended(Stream::Inbox), noon());
    assert_eq!(ended, [ShellEffect::Follow(Stream::Inbox)]);
    assert_eq!(shell.connection(Stream::Inbox), Connection::Connecting);

    let unreachable = ShellInput::Refused {
        stream: Stream::Inbox,
        refusal: Refusal::Unreachable,
    };
    assert_eq!(
        shell.handle(unreachable, noon()),
        [],
        "the app tries again by itself"
    );
    assert_eq!(shell.connection(Stream::Inbox), Connection::NoDaemon);

    let not_served = ShellInput::Refused {
        stream: Stream::Inbox,
        refusal: Refusal::NotServed,
    };
    shell.handle(not_served, noon());
    assert_eq!(shell.connection(Stream::Inbox), Connection::NotServed);
    assert_eq!(shell.heard_at(Stream::Inbox), Some(morning()));
}

#[test]
fn a_window_that_comes_to_the_front_refreshes_while_it_is_live_and_not_before() {
    let mut shell = Shell::new();
    assert_eq!(shell.handle(ShellInput::WindowActivated, morning()), []);

    shell.handle(ShellInput::Heard(Stream::Inbox), morning());
    assert_eq!(
        shell.handle(ShellInput::WindowActivated, morning()),
        [ShellEffect::Refresh(Stream::Inbox)]
    );

    shell.handle(ShellInput::Ended(Stream::Inbox), morning());
    assert_eq!(shell.handle(ShellInput::WindowActivated, morning()), []);
}

#[test]
fn the_keys_are_where_they_were_last_said_to_be() {
    let mut shell = Shell::new();

    shell.handle(ShellInput::Focused(Focus::Text), morning());
    assert_eq!(shell.focus(), Focus::Text);

    shell.handle(ShellInput::Focused(Focus::Commands), morning());
    assert_eq!(shell.focus(), Focus::Commands);
}
