//! The commands of a terminal by their names, with their keys. Every key of them has `⌘`: the others are the session's.

use komrade_hq_shell::{Group, Kind, Named, Zoom};

use crate::state::{TerminalCommand, TerminalState};

/// Every named command of a terminal. The keys are fixed, and are the terminal's only while the keys are in it.
pub const COMMANDS: &[Named<TerminalCommand, TerminalState>] = &[
    Named::new(
        "Copy from the terminal",
        Group::Window,
        Kind::Acts,
        TerminalCommand::Copy,
        TerminalState::has_selection,
    )
    .with_keys("⌘C", &["cmd-c"]),
    Named::new(
        "Paste into the terminal",
        Group::Window,
        Kind::Acts,
        TerminalCommand::Paste,
        TerminalState::is_live,
    )
    .with_keys("⌘V", &["cmd-v"]),
    Named::new(
        "Select all of the terminal",
        Group::Window,
        Kind::Acts,
        TerminalCommand::SelectAll,
        TerminalState::is_shown,
    )
    .with_keys("⌘A", &["cmd-a"]),
    // ⌘+ is ⌘= on a keyboard that has + over =, and reaches the app as either, with or without its shift.
    Named::new(
        "Larger text in the terminal",
        Group::Window,
        Kind::Acts,
        TerminalCommand::ZoomIn,
        |terminal: &TerminalState| terminal.can_zoom(Zoom::larger),
    )
    .with_keys("⌘+", &["cmd-+", "cmd-=", "cmd-shift-="]),
    Named::new(
        "Smaller text in the terminal",
        Group::Window,
        Kind::Acts,
        TerminalCommand::ZoomOut,
        |terminal: &TerminalState| terminal.can_zoom(Zoom::smaller),
    )
    .with_keys("⌘−", &["cmd--"]),
    Named::new(
        "Actual size of the terminal",
        Group::Window,
        Kind::Acts,
        TerminalCommand::ZoomReset,
        |terminal: &TerminalState| terminal.can_zoom(|_| Zoom::ACTUAL),
    )
    .with_keys("⌘0", &["cmd-0"]),
    Named::new(
        "Show the terminal again",
        Group::Window,
        Kind::Acts,
        TerminalCommand::ShowAgain,
        TerminalState::has_ended,
    ),
];
