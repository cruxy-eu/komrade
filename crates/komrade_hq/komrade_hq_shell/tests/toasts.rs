//! The toasts of the shell: which are in sight, and how long.

use chrono::TimeDelta;
use komrade_hq_shell::{
    Copied, CopyButton, Shell, ShellCommand, ShellEffect, ShellInput, TOASTS_IN_SIGHT, Timestamp,
    Toast, ToastButton, ToastCommand, ToastId, ToastSubject, ToastTone, WARNING_SHOWN_FOR,
};

fn nine() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn toast(about: &str, tone: ToastTone) -> Toast {
    Toast {
        about: ToastSubject::new(about),
        tone,
        title: about.to_owned(),
        reason: "a reason".to_owned(),
        button: None,
    }
}

fn say(shell: &mut Shell, toast: Toast, now: Timestamp) -> ToastId {
    assert_eq!(shell.handle(ShellInput::Say(toast), now), []);
    shell.toasts().last().expect("a toast").id
}

fn run(shell: &mut Shell, id: ToastId, command: ToastCommand, now: Timestamp) -> Vec<ShellEffect> {
    let command = ShellCommand::Toast { id, command };
    shell.handle(ShellInput::Command(command), now)
}

fn titles(shell: &Shell) -> Vec<&str> {
    let toasts = shell.toasts().iter();
    toasts.map(|shown| shown.toast.title.as_str()).collect()
}

#[test]
fn a_failure_stays_until_i_dismiss_it() {
    let mut shell = Shell::new();
    let failed = say(&mut shell, toast("failed", ToastTone::Failed), nine());
    assert_eq!(shell.wakes_at(), None);
    shell.handle(ShellInput::TimePassed, nine() + TimeDelta::days(1));
    assert_eq!(titles(&shell), ["failed"]);

    let told = run(&mut shell, failed, ToastCommand::Dismiss, nine());
    assert_eq!(titles(&shell), Vec::<&str>::new());
    let about = ToastSubject::new("failed");
    assert_eq!(
        told,
        [ShellEffect::Dismissed(about)],
        "who said it hears so"
    );
}

#[test]
fn a_warning_and_what_was_done_go_by_themselves_when_their_time_is_over() {
    for tone in [ToastTone::Warning, ToastTone::Done] {
        let mut shell = Shell::new();
        say(&mut shell, toast("said", tone), nine());
        let goes_at = nine() + WARNING_SHOWN_FOR;
        assert_eq!(shell.wakes_at(), Some(goes_at));

        shell.handle(ShellInput::TimePassed, goes_at - TimeDelta::seconds(1));
        assert_eq!(titles(&shell), ["said"]);
        shell.handle(ShellInput::TimePassed, goes_at);
        assert_eq!(titles(&shell), Vec::<&str>::new());
        assert_eq!(shell.wakes_at(), None);
    }
}

#[test]
fn the_mouse_holds_a_warning_and_its_time_starts_again_when_it_leaves() {
    let mut shell = Shell::new();
    let warning = say(&mut shell, toast("warning", ToastTone::Warning), nine());
    run(&mut shell, warning, ToastCommand::Hold, nine());
    let later = nine() + TimeDelta::hours(1);
    shell.handle(ShellInput::TimePassed, later);
    assert_eq!(titles(&shell), ["warning"]);

    run(&mut shell, warning, ToastCommand::Release, later);
    assert_eq!(shell.wakes_at(), Some(later + WARNING_SHOWN_FOR));
    shell.handle(ShellInput::TimePassed, later + WARNING_SHOWN_FOR);
    assert_eq!(titles(&shell), Vec::<&str>::new());
}

#[test]
fn a_toast_about_the_same_takes_the_place_of_the_old_one_as_the_newest() {
    let mut shell = Shell::new();
    let old = say(&mut shell, toast("one", ToastTone::Failed), nine());
    say(&mut shell, toast("two", ToastTone::Failed), nine());
    let new = say(&mut shell, toast("one", ToastTone::Failed), nine());
    assert_eq!(titles(&shell), ["two", "one"]);
    assert_ne!(old, new);

    shell.handle(ShellInput::Unsay(ToastSubject::new("two")), nine());
    assert_eq!(titles(&shell), ["one"]);
}

#[test]
fn the_newest_are_in_sight_and_an_older_failure_waits_for_room() {
    let mut shell = Shell::new();
    let mut newest = None;
    for name in ["one", "two", "three", "four"] {
        newest = Some(say(&mut shell, toast(name, ToastTone::Failed), nine()));
    }
    assert_eq!(titles(&shell), ["two", "three", "four"]);
    assert_eq!(shell.toasts().len(), TOASTS_IN_SIGHT);

    let newest = newest.expect("four were said");
    run(&mut shell, newest, ToastCommand::Dismiss, nine());
    assert_eq!(titles(&shell), ["one", "two", "three"]);
}

#[test]
fn escape_dismisses_the_newest_and_does_nothing_without_a_toast() {
    let mut shell = Shell::new();
    assert_eq!(shell.dismissed_by("escape"), None);
    say(&mut shell, toast("one", ToastTone::Failed), nine());
    say(&mut shell, toast("two", ToastTone::Failed), nine());
    assert_eq!(shell.dismissed_by("j"), None);

    let command = shell.dismissed_by("escape").expect("it dismisses");
    shell.handle(ShellInput::Command(command), nine());
    assert_eq!(titles(&shell), ["one"]);
}

#[test]
fn the_button_copies_its_text_and_the_toast_stays() {
    let mut shell = Shell::new();
    let button = CopyButton {
        label: "Copy command",
        copies: "a command".to_owned(),
        what: Copied::Command,
    };
    let failed = Toast {
        button: Some(ToastButton::Copies(button)),
        ..toast("failed", ToastTone::Failed)
    };
    let failed = say(&mut shell, failed, nine());
    let text = "a command".to_owned();
    assert_eq!(
        run(&mut shell, failed, ToastCommand::Press, nine()),
        [ShellEffect::Copy { text }]
    );
    assert_eq!(titles(&shell), ["failed"]);
}

#[test]
fn over_the_button_that_copies_my_words_is_their_first_line_and_no_debug_says_it() {
    let button = |copies: &str, what| CopyButton {
        label: "Copy",
        copies: copies.to_owned(),
        what,
    };
    let words = button("\n  Is this right?\nI doubt it.", Copied::MyWords);
    assert_eq!(words.over_it(), Some("Is this right?"));
    assert!(!format!("{words:?}").contains("right"));
    assert_eq!(button("ls", Copied::Command).over_it(), None);
}

#[test]
fn a_button_that_shows_something_says_what_the_toast_is_about_and_takes_it_away() {
    let mut shell = Shell::new();
    let label = "Show it";
    let failed = Toast {
        button: Some(ToastButton::Shows { label }),
        ..toast("failed", ToastTone::Failed)
    };
    let about = failed.about.clone();
    let failed = say(&mut shell, failed, nine());
    assert_eq!(
        run(&mut shell, failed, ToastCommand::Press, nine()),
        [ShellEffect::ShowWhatIsSaid(about)]
    );
    assert_eq!(titles(&shell), Vec::<&str>::new());
}

#[test]
fn a_warning_that_newer_toasts_push_out_of_sight_is_not_held_any_more() {
    let mut shell = Shell::new();
    let warning = say(&mut shell, toast("warning", ToastTone::Warning), nine());
    run(&mut shell, warning, ToastCommand::Hold, nine());
    let later = nine() + TimeDelta::hours(1);
    for name in ["one", "two"] {
        say(&mut shell, toast(name, ToastTone::Failed), later);
    }
    assert_eq!(shell.wakes_at(), None, "it is in sight, and held");

    say(&mut shell, toast("three", ToastTone::Failed), later);
    assert_eq!(titles(&shell), ["one", "two", "three"]);
    assert_eq!(shell.wakes_at(), Some(later + WARNING_SHOWN_FOR));
    run(&mut shell, warning, ToastCommand::Hold, later);
    assert_eq!(shell.wakes_at(), Some(later + WARNING_SHOWN_FOR));
}
