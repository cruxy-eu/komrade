//! The shell, driven as the app drives it: what happens to the window and its streams in, effects out.

use komrade_hq_shell::{
    ChangeRef, Connection, Focus, Refusal, Screen, Shell, ShellEffect, ShellInput, Stream,
    Timestamp, UnreadCounts,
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

/// The change of `branch` of widgets.
fn change(branch: &str) -> ChangeRef {
    ChangeRef {
        repository: "example.com/acme/widgets".parse().unwrap(),
        branch: branch.to_owned(),
    }
}

#[test]
fn a_window_follows_the_change_it_looks_at_and_another_one_when_it_looks_elsewhere() {
    let mut shell = Shell::new();
    assert_eq!(shell.looking(), None);

    let looked = shell.handle(ShellInput::Looked(Some(change("one"))), morning());
    assert_eq!(looked, [ShellEffect::LookAt(Some(change("one")))]);
    assert_eq!(shell.looking(), Some(&change("one")));
    assert_eq!(shell.connection(Stream::Change), Connection::Connecting);

    // The same change again is the same look.
    assert_eq!(
        shell.handle(ShellInput::Looked(Some(change("one"))), morning()),
        []
    );
    shell.handle(ShellInput::Heard(Stream::Change), morning());
    assert_eq!(shell.connection(Stream::Change), Connection::Live);
    assert_eq!(shell.heard_at(Stream::Change), Some(morning()));

    let elsewhere = shell.handle(ShellInput::Looked(Some(change("two"))), noon());
    assert_eq!(elsewhere, [ShellEffect::LookAt(Some(change("two")))]);
    assert_eq!(shell.connection(Stream::Change), Connection::Connecting);
    assert_eq!(shell.heard_at(Stream::Change), None);

    let away = shell.handle(ShellInput::Looked(None), noon());
    assert_eq!(away, [ShellEffect::LookAt(None)]);
    assert_eq!(shell.looking(), None);
}

#[test]
fn the_stream_of_a_change_that_ends_by_itself_is_opened_again_while_the_window_looks_at_it() {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Looked(Some(change("one"))), morning());
    shell.handle(ShellInput::Heard(Stream::Change), morning());

    let ended = shell.handle(ShellInput::Ended(Stream::Change), noon());

    assert_eq!(ended, [ShellEffect::LookAt(Some(change("one")))]);
    assert_eq!(shell.connection(Stream::Change), Connection::Connecting);
    // What it brought stays as old as it is.
    assert_eq!(shell.heard_at(Stream::Change), Some(morning()));

    shell.handle(ShellInput::Looked(None), noon());
    assert_eq!(shell.handle(ShellInput::Ended(Stream::Change), noon()), []);
}

#[test]
fn a_change_that_the_daemon_does_not_know_says_so_and_is_not_tried_again() {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Looked(Some(change("one"))), morning());
    let not_known = ShellInput::Refused {
        stream: Stream::Change,
        refusal: Refusal::NotKnown,
    };

    assert_eq!(shell.handle(not_known, morning()), []);

    assert_eq!(shell.connection(Stream::Change), Connection::NotKnown);
    // The inbox is another stream, and stands as it did.
    assert_eq!(shell.connection(Stream::Inbox), Connection::Connecting);
}

#[test]
fn coming_to_the_front_asks_once_whichever_streams_are_live() {
    let mut shell = live();
    shell.handle(ShellInput::Looked(Some(change("one"))), morning());
    shell.handle(ShellInput::Heard(Stream::Change), morning());

    assert_eq!(
        shell.handle(ShellInput::WindowActivated, noon()),
        [ShellEffect::Refresh(Stream::Inbox)]
    );
}

#[test]
fn counting_another_head_follows_the_inbox_and_the_change_again_and_the_same_head_changes_nothing()
{
    let mut shell = live();
    let looked = change("feature/one");
    shell.handle(ShellInput::Looked(Some(looked.clone())), morning());
    shell.handle(ShellInput::Heard(Stream::Change), morning());

    let same = shell.handle(ShellInput::Counted(UnreadCounts::Pushed), noon());
    let here = shell.handle(ShellInput::Counted(UnreadCounts::Here), noon());

    assert_eq!(same, []);
    assert_eq!(
        here,
        [
            ShellEffect::Follow(Stream::Inbox),
            ShellEffect::LookAt(Some(looked)),
        ]
    );
    assert_eq!(shell.unread_counts(), UnreadCounts::Here);
    assert_eq!(shell.connection(Stream::Inbox), Connection::Connecting);
    assert_eq!(shell.connection(Stream::Change), Connection::Connecting);
}

#[test]
fn a_window_starts_on_the_head_its_settings_count() {
    assert_eq!(Shell::new().unread_counts(), UnreadCounts::Pushed);
    assert_eq!(
        Shell::counting(UnreadCounts::Here).unread_counts(),
        UnreadCounts::Here
    );
}
