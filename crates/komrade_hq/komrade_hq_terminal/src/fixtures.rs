//! Terminals to show without a daemon: what tmux writes to a terminal that attaches, and the state that read it.

use komrade_hq_shell::Timestamp;
use komrade_kernel::SessionId;

use crate::size::Size;
use crate::state::{
    KeysAt, StreamSaid, TerminalConfig, TerminalEvent, TerminalInput, TerminalState,
};

/// A session that is made up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fixture {
    /// An agent at work, with its field at the bottom.
    Agent,
    /// A shell after a build.
    Shell,
    /// Every way in which a character can look, all colours, and wide characters.
    Looks,
}

impl Fixture {
    pub const ALL: [Self; 3] = [Self::Agent, Self::Shell, Self::Looks];

    pub fn name(self) -> &'static str {
        match self {
            Self::Agent => "claude",
            Self::Shell => "shell",
            Self::Looks => "looks",
        }
    }

    pub fn session(self) -> SessionId {
        SessionId::from(self.name())
    }

    /// What tmux writes to a terminal of `size` that attaches to the session. Rows for which there is no room are
    /// left out.
    pub fn bytes(self, size: Size) -> Vec<u8> {
        let lines = match self {
            Self::Agent => agent(),
            Self::Shell => shell(),
            Self::Looks => looks(),
        };
        let status = usize::from(size.rows());
        // The screen, the cursor keys, a paste and the mouse, as tmux asks for them. No line runs on into the next.
        let mut text =
            "\x1b[?1049h\x1b[H\x1b[2J\x1b[?1h\x1b=\x1b[?2004h\x1b[?1006h\x1b[?1000h\x1b[?1002h\x1b[?7l"
                .to_owned();
        let mut cursor = (1, 1);
        for (row, line) in (1..status).zip(&lines) {
            let (line, has_cursor) = match line.strip_suffix(CURSOR) {
                Some(line) => (line, true),
                None => (line.as_str(), false),
            };
            text += &format!("\x1b[{row};1H\x1b[m{line}");
            if has_cursor {
                cursor = (row, 3);
            }
        }
        text += &format!(
            "\x1b[{status};1H\x1b[30;42m[gadgets/live-stream/{name}] 0:{name}*\x1b[K\x1b[m",
            name = self.name()
        );
        text += &format!("\x1b[{};{}H\x1b[?7h\x1b[?25h", cursor.0, cursor.1);
        text.into_bytes()
    }

    /// A window that shows the session in a terminal of `size`, with the keys in it.
    pub fn state(self, size: Size, now: Timestamp) -> TerminalState {
        let config = TerminalConfig::default();
        let rested = now + config.attach_after;
        let mut state = TerminalState::with_config(config);
        let session = self.session();
        let resized = TerminalInput::Resized {
            session: session.clone(),
            size,
        };
        state.handle(resized, now);
        state.handle(TerminalInput::Keys(KeysAt::Terminal), now);
        let shows = TerminalInput::Show {
            in_sight: vec![session.clone()],
            at: Some(session),
        };
        state.handle(shows, now);
        let events = state.handle(TerminalInput::Woke, rested);
        for event in events {
            if let TerminalEvent::Attach { attach, .. } = event {
                for said in [StreamSaid::Opened, StreamSaid::Bytes(self.bytes(size))] {
                    state.handle(TerminalInput::Stream { attach, said }, now);
                }
            }
        }
        state
    }
}

/// The end of the line that has the cursor, after its prompt of two columns. It is not written.
const CURSOR: char = '\0';

/// The session of the mockup.
fn agent() -> Vec<String> {
    [
        "\x1b[97m> Give every change of the stream a revision, so that a",
        "\x1b[97m  client notices when it missed one.",
        "",
        "• I read how the publisher sends to its followers.",
        "\x1b[90m  gadgets_api/src/revision.rs, 84 lines",
        "",
        "• publish() counts, and tells nobody the number.",
        "  It should hand the revision to every follower.",
        "",
        "• Changed gadgets_api/src/revision.rs \x1b[32m+9\x1b[m \x1b[31m-3",
        "• Changed gadgets_server/src/stream.rs \x1b[32m+4\x1b[m \x1b[31m-2",
        "",
        "• Ran the tests of gadgets_api",
        "\x1b[90m  41 passed",
        "",
        "\x1b[97mWriting a test for the gap…\x1b[m \x1b[90m2m 10s",
        "",
        "\x1b[97m>\x1b[m \0",
    ]
    .map(str::to_owned)
    .to_vec()
}

fn shell() -> Vec<String> {
    [
        "\x1b[94m~/work/gadgets/live-stream feature/api/operations",
        "\x1b[32m❯\x1b[m cargo check",
        "\x1b[1;32m    Checking\x1b[m gadgets_api v0.1.0",
        "\x1b[1;33mwarning\x1b[m\x1b[1m: unused variable: `revision`",
        "  \x1b[1;34m-->\x1b[m gadgets_api/src/revision.rs:12:9",
        "\x1b[1;32m    Finished\x1b[m `dev` profile in 2.31s",
        "",
        "\x1b[94m~/work/gadgets/live-stream feature/api/operations",
        "\x1b[32m❯\x1b[m \0",
    ]
    .map(str::to_owned)
    .to_vec()
}

fn looks() -> Vec<String> {
    let of = |colours: &mut dyn Iterator<Item = u8>| -> String {
        colours.map(|n| format!("\x1b[48;5;{n}m  ")).collect()
    };
    let mut lines = [
        "\x1b[1mbold\x1b[m \x1b[2mfaint\x1b[m \x1b[3mitalic\x1b[m \x1b[9mstruck\x1b[m \x1b[7mreversed\x1b[m \x1b[8mhidden\x1b[m",
        "\x1b[4msingle\x1b[m \x1b[4:2mdouble\x1b[m \x1b[4:3mcurly\x1b[m \x1b[4:4mdotted\x1b[m \x1b[4:5mdashed\x1b[m \x1b[4:3;58:2::235:87:87mred below",
        "wide 漢字 and 한글, narrow again, e\u{301} with an accent",
        "\x1b[38;2;242;153;74many colour\x1b[m \x1b[48;2;36;37;43mand behind it",
        "┌──────┬──────┐ ╭──────╮ ┏━━━┳━━━┓ ▁▂▃▄▅▆▇█ ▐▛███▜▌",
        "│ box  │ ░▒▓  │ │ round│ ┣━━━╋━━━┫ █▉▊▋▌▍▎▏ ▝▜█████▛▘",
        "└──────┴──────┘ ╰──────╯ ┗━━━┻━━━┛          ▘▘ ▝▝",
        "╔══╦══╗ ╓──╥──╖ ╒══╤══╕ ┌┄┄┄┐ ┏╍╍╍┓ ╭┈┈┈╮  ╱╲",
        "╠══╬══╣ ╟──╫──╢ ╞══╪══╡ ┆   ┆ ╏   ╏ ┊   ┊ ╱  ╲",
        "║  ║  ║ ║  ║  ║ │  │  │ ┆   ┆ ╏   ╏ ┊   ┊ ╲  ╱",
        "╚══╩══╝ ╙──╨──╜ ╘══╧══╛ └┄┄┄┘ ┗╍╍╍┛ ╰┈┈┈╯  ╲╱",
    ]
    .map(str::to_owned)
    .to_vec();
    lines.push(of(&mut (0..16)));
    lines.extend((0..6).map(|row| of(&mut (16 + row * 36..16 + (row + 1) * 36))));
    lines.push(of(&mut (232..=255)));
    lines.push("\x1b[32m❯\x1b[m \0".to_owned());
    lines
}
