//! A terminal as the window drives it: what its stream writes, what I do, and what the window shows.

use std::collections::BTreeMap;
use std::sync::Arc;

use komrade_hq_shell::{Attention, Focus, Timestamp, Zoom, command_for};
use komrade_hq_terminal::fixtures::Fixture;
use komrade_hq_terminal::{
    AttachId, COMMANDS, CursorShape, End, Half, Key, KeyPress, KeysAt, Modifiers, MouseButton,
    MouseDid, MouseInput, Palette, Place, Pointed, Rgb, Screen, ShownTerminal, Size, SizeWeight,
    Stand, StreamSaid, TerminalCommand, TerminalConfig, TerminalEvent, TerminalInput,
    TerminalState, UnderlineShape, WhenDown, Width,
};
use komrade_kernel::SessionId;

fn size(columns: u16, rows: u16) -> Size {
    Size::new(columns, rows).unwrap()
}

/// `milliseconds` after the start of a test.
fn at(milliseconds: u64) -> Timestamp {
    let start: Timestamp = "2026-01-01T09:00:00Z".parse().unwrap();
    start + std::time::Duration::from_millis(milliseconds)
}

/// How long a session is in front before it is attached to.
fn attach_after() -> std::time::Duration {
    TerminalConfig::default().attach_after
}

const SHIFT: Modifiers = Modifiers {
    shift: true,
    control: false,
    option: false,
    command: false,
};

/// A window with a session in front.
struct Window {
    state: TerminalState,
    attach: AttachId,
}

impl Window {
    /// The session `claude`, live in a terminal of 20 by 5 with the keys in it, which wrote nothing yet.
    fn live() -> Self {
        let mut state = TerminalState::new();
        state.handle(resized("claude", size(20, 5)), at(0));
        state.handle(TerminalInput::Keys(KeysAt::Terminal), at(0));
        state.handle(show("claude"), at(0));
        let attach = attached(&rest(&mut state));
        let mut window = Self { state, attach };
        window.hear(StreamSaid::Opened);
        window
    }

    fn take(&mut self, input: TerminalInput) -> Vec<TerminalEvent> {
        self.state.handle(input, at(0))
    }

    fn hear(&mut self, said: StreamSaid) -> Vec<TerminalEvent> {
        let attach = self.attach;
        self.take(TerminalInput::Stream { attach, said })
    }

    /// The terminal writes `text`, and what comes back is what the state wants done.
    fn reads(&mut self, text: &str) -> Vec<TerminalEvent> {
        self.hear(StreamSaid::Bytes(text.as_bytes().to_vec()))
    }

    fn mouse(&mut self, did: MouseDid, (row, column): (usize, usize)) -> Vec<TerminalEvent> {
        self.mouse_with(did, (row, column), Modifiers::default())
    }

    fn mouse_with(
        &mut self,
        did: MouseDid,
        (row, column): (usize, usize),
        modifiers: Modifiers,
    ) -> Vec<TerminalEvent> {
        self.take(TerminalInput::Mouse {
            session: SessionId::from("claude"),
            did: MouseInput {
                did,
                at: Pointed {
                    place: Place { row, column },
                    half: Half::Left,
                },
                modifiers,
            },
        })
    }

    fn copied(&mut self) -> Vec<TerminalEvent> {
        self.take(TerminalInput::Command(TerminalCommand::Copy))
    }

    fn shown(&self) -> &ShownTerminal {
        shown(&self.state)
    }

    fn screen(&self) -> &Screen {
        &self.shown().screen
    }

    fn text(&self) -> Vec<String> {
        self.screen().rows.iter().map(|row| row.text()).collect()
    }

    fn wrote(&self, bytes: &str) -> Vec<TerminalEvent> {
        vec![TerminalEvent::Write {
            attach: self.attach,
            bytes: bytes.as_bytes().to_vec(),
        }]
    }
}

/// One session alone, which I am at.
fn show(session: &str) -> TerminalInput {
    show_all(&[session], session)
}

fn show_all(in_sight: &[&str], at: &str) -> TerminalInput {
    TerminalInput::Show {
        in_sight: in_sight.iter().map(|it| SessionId::from(*it)).collect(),
        at: Some(SessionId::from(at)),
    }
}

fn resized(session: &str, size: Size) -> TerminalInput {
    TerminalInput::Resized {
        session: SessionId::from(session),
        size,
    }
}

/// The session in front was there for long enough.
fn rest(state: &mut TerminalState) -> Vec<TerminalEvent> {
    state.handle(TerminalInput::Woke, at(0) + attach_after())
}

fn shown(state: &TerminalState) -> &ShownTerminal {
    state.view().mine().expect("I am at a session")
}

fn attached(events: &[TerminalEvent]) -> AttachId {
    let attach = events.iter().find_map(|event| match event {
        TerminalEvent::Attach { attach, .. } => Some(*attach),
        _ => None,
    });
    attach.expect("the state attaches")
}

fn copied(text: &str) -> Vec<TerminalEvent> {
    vec![TerminalEvent::Copied {
        text: text.to_owned(),
    }]
}

fn key(name: &str, modifiers: Modifiers, text: Option<&str>) -> TerminalInput {
    TerminalInput::Key(KeyPress {
        key: Key::named(name).unwrap(),
        modifiers,
        text: text.map(str::to_owned),
    })
}

const PRESSED: MouseDid = MouseDid::Pressed {
    button: MouseButton::Left,
    clicks: 1,
};
const RELEASED: MouseDid = MouseDid::Released {
    button: MouseButton::Left,
};

#[test]
fn what_a_session_writes_is_on_the_screen_and_what_i_type_is_written_to_it() {
    let mut window = Window::live();

    window.reads("\x1b[32m❯\x1b[m cargo");
    assert_eq!(window.text(), ["❯ cargo", "", "", "", ""]);
    let prompt = &window.screen().rows[0].cells[0];
    assert_eq!(prompt.foreground, Palette::default().ansi[2]);
    let cursor = window.screen().cursor_at;
    assert_eq!((cursor.row, cursor.column), (0, 7));

    let shift_enter = window.take(key("enter", SHIFT, None));
    assert_eq!(shift_enter, window.wrote("\x1b\r"));
}

#[test]
fn a_session_is_attached_to_once_it_rested_in_front_and_there_is_room_for_it() {
    let mut state = TerminalState::new();
    let rested = at(0) + attach_after();
    let shows = state.handle(show("claude"), at(0));
    assert_eq!(shows, [TerminalEvent::WakeAt(rested)]);
    assert_eq!(shown(&state).stand, Stand::Connecting);
    assert_eq!(rest(&mut state), []);

    let events = state.handle(resized("claude", size(90, 30)), rested);
    assert_eq!(
        events,
        [TerminalEvent::Attach {
            attach: attached(&events),
            session: SessionId::from("claude"),
            size: size(90, 30),
            weight: SizeWeight::Decides,
            when_down: WhenDown::SaysSo,
        }]
    );
    assert_eq!(shown(&state).screen.rows.len(), 30);
    assert_eq!(rest(&mut state), []);
}

#[test]
fn passing_a_session_attaches_to_nothing() {
    let mut state = TerminalState::new();
    state.handle(resized("claude", size(20, 5)), at(0));
    state.handle(show("claude"), at(0));
    state.handle(resized("shell", size(20, 5)), at(0));
    state.handle(show("shell"), at(100));

    // The moment of the one that I passed.
    let shell_rested = at(100) + attach_after();
    assert_eq!(rest(&mut state), [TerminalEvent::WakeAt(shell_rested)]);
    let events = state.handle(TerminalInput::Woke, shell_rested);
    assert!(matches!(
        &events[..],
        [TerminalEvent::Attach { session, .. }] if *session == SessionId::from("shell")
    ));
}

#[test]
fn the_size_counts_only_while_the_window_is_in_front() {
    let mut window = Window::live();
    let attach = window.attach;
    let told = |columns, rows, weight| {
        vec![TerminalEvent::Resize {
            attach,
            size: size(columns, rows),
            weight,
        }]
    };

    let behind = window.take(TerminalInput::Window(Attention::Behind));
    assert_eq!(behind, told(20, 5, SizeWeight::GivesWay));
    let larger = window.take(resized("claude", size(30, 6)));
    assert_eq!(larger, told(30, 6, SizeWeight::GivesWay));
    let in_front = window.take(TerminalInput::Window(Attention::InFront));
    assert_eq!(in_front, told(30, 6, SizeWeight::Decides));

    assert_eq!(window.take(resized("claude", size(30, 6))), []);
    assert_eq!(window.screen().rows.len(), 6);
    assert_eq!(window.screen().rows[0].cells.len(), 30);
}

#[test]
fn a_window_that_is_behind_attaches_without_a_say_over_the_size() {
    let mut state = TerminalState::new();
    state.handle(TerminalInput::Window(Attention::Behind), at(0));
    state.handle(resized("claude", size(20, 5)), at(0));
    state.handle(show("claude"), at(0));
    assert!(matches!(
        rest(&mut state)[..],
        [TerminalEvent::Attach {
            weight: SizeWeight::GivesWay,
            ..
        }]
    ));
}

#[test]
fn a_session_that_is_not_shown_stays_attached_and_gives_way_on_its_size() {
    let mut window = Window::live();
    window.reads("hello");
    let claude = window.attach;
    let told = |columns, rows, weight| TerminalEvent::Resize {
        attach: claude,
        size: size(columns, rows),
        weight,
    };

    let leaves = window.take(show("shell"));
    assert_eq!(
        leaves,
        [
            TerminalEvent::WakeAt(at(0) + attach_after()),
            told(20, 5, SizeWeight::GivesWay)
        ]
    );
    assert_eq!(window.text()[0], "");
    window.take(resized("shell", size(20, 5)));
    let shell = attached(&rest(&mut window.state));
    assert_ne!(shell, claude);

    // It is read and answered as before, and the room of another one is not its own.
    assert_eq!(window.reads(" you\x1b[6n"), window.wrote("\x1b[1;10R"));
    assert_eq!(window.text()[0], "");
    assert_eq!(
        window.take(resized("shell", size(30, 6))),
        [TerminalEvent::Resize {
            attach: shell,
            size: size(30, 6),
            weight: SizeWeight::Decides,
        }]
    );

    // It is there at once when I come back, and nothing attaches to it again.
    let back = window.take(show("claude"));
    let shell_gives_way = TerminalEvent::Resize {
        attach: shell,
        size: size(30, 6),
        weight: SizeWeight::GivesWay,
    };
    assert_eq!(back, [shell_gives_way], "its pane may have another size");
    assert_eq!(window.text()[0], "hello you");
    let drawn = window.take(resized("claude", size(40, 8)));
    assert_eq!(drawn, [told(40, 8, SizeWeight::Decides)], "one size");
    assert_eq!(window.shown().stand, Stand::Live);
    assert_eq!(rest(&mut window.state), []);
}

#[test]
fn a_program_hears_that_the_button_is_up_when_i_go_to_another_session() {
    let mut window = Window::live();
    window.reads("\x1b[?1002h\x1b[?1006h");
    window.mouse(PRESSED, (1, 2));
    let leaves = window.take(show("shell"));
    assert_eq!(leaves[..1], window.wrote("\x1b[<0;3;2m"));
}

#[test]
fn a_forgotten_session_is_let_go_of_and_leaves_no_screen() {
    let mut window = Window::live();
    window.reads("hello");
    let attach = window.attach;

    let session = SessionId::from("claude");
    let events = window.take(TerminalInput::Forget { session });
    assert_eq!(events, [TerminalEvent::Detach { attach }]);
    assert_eq!(window.state.view().in_sight, []);
    assert_eq!(window.reads("too late"), []);

    window.take(show("claude"));
    assert_eq!(window.text()[0], "");
}

#[test]
fn a_terminal_says_how_it_stands_and_takes_keys_only_while_it_is_live() {
    let mut window = Window::live();
    window.reads("hello");
    let x = || key("x", Modifiers::default(), Some("x"));
    assert_eq!(window.take(x()), window.wrote("x"));

    let reason = "the daemon went away".to_owned();
    window.hear(StreamSaid::Lost {
        reason: reason.clone(),
    });
    assert_eq!(window.shown().stand, Stand::Lost { reason });
    assert_eq!(window.text()[0], "hello");
    assert_eq!(window.take(x()), []);

    // The new stream starts on an empty screen, and the old one stays until it writes.
    window.hear(StreamSaid::Opened);
    assert_eq!(window.shown().stand, Stand::Live);
    assert_eq!(window.text()[0], "hello");
    window.reads("new");
    assert_eq!(window.text()[0], "new");
    assert_eq!(window.take(x()), window.wrote("x"));
}

#[test]
fn a_terminal_that_ended_is_shown_again_when_i_say_so() {
    let mut window = Window::live();
    let again = TerminalInput::Command(TerminalCommand::ShowAgain);
    assert_eq!(window.take(again.clone()), []);

    window.hear(StreamSaid::Ended(End::Detached));
    assert_eq!(window.shown().stand, Stand::Ended(End::Detached));
    let named = COMMANDS
        .iter()
        .find(|named| named.command == TerminalCommand::ShowAgain)
        .unwrap();
    assert!((named.when)(&window.state));

    // Going away and coming back is not saying so.
    window.take(show("shell"));
    window.take(show("claude"));
    // The pane draws an ended terminal too, and says how large it is.
    assert_eq!(window.take(resized("claude", size(20, 5))), []);
    assert_eq!(rest(&mut window.state), []);
    assert_eq!(window.shown().stand, Stand::Ended(End::Detached));

    let ended = window.attach;
    let events = window.take(again);
    assert_ne!(attached(&events), ended);
    assert!(matches!(
        events[..],
        [TerminalEvent::Attach {
            when_down: WhenDown::StartsIt,
            ..
        }]
    ));
    assert_eq!(window.shown().stand, Stand::Connecting);
}

#[test]
fn the_cells_have_the_colours_to_draw() {
    let mut window = Window::live();
    window
        .reads("\x1b[38;5;208;44ma\x1b[7mb\x1b[m\x1b[2;31mc\x1b[m\x1b[8md\x1b[m\x1b[38;2;1;2;3me");

    let Palette {
        ansi,
        foreground,
        background,
        ..
    } = Palette::default();
    let orange = Rgb::hex(0xff8700);
    let cells = &window.screen().rows[0].cells;
    let colours = |at: usize| (cells[at].foreground, cells[at].background);
    assert_eq!(colours(0), (orange, ansi[4]));
    assert_eq!(colours(1), (ansi[4], orange));
    assert_eq!(colours(2), (Rgb::hex(0x9c3a3a), background));
    assert_eq!(colours(3), (background, background));
    assert_eq!(colours(4), (Rgb::hex(0x010203), background));
    assert_eq!(colours(5), (foreground, background));
}

#[test]
fn the_cells_have_their_attributes() {
    let mut window = Window::live();
    window.reads("\x1b[1ma\x1b[m\x1b[3;9mb\x1b[m\x1b[4:3;58:2::9:8:7mc\x1b[m\x1b[4md");

    let cells = &window.screen().rows[0].cells;
    assert!(cells[0].style.bold);
    assert!(cells[1].style.italic && cells[1].style.struck);
    let curly = cells[2].style.underline.unwrap();
    assert_eq!(curly.shape, UnderlineShape::Curly);
    assert_eq!(curly.colour, Rgb::hex(0x090807));
    let single = cells[3].style.underline.unwrap();
    assert_eq!(single.shape, UnderlineShape::Single);
    assert_eq!(single.colour, cells[3].foreground);
}

#[test]
fn a_wide_character_takes_two_cells_and_an_accent_none() {
    let mut window = Window::live();
    window.reads("漢e\u{301}!\x1b[1;2H");

    let row = &window.screen().rows[0];
    let widths: Vec<_> = row.cells.iter().take(4).map(|cell| cell.width).collect();
    assert_eq!(
        widths,
        [Width::Wide, Width::RestOfWide, Width::Narrow, Width::Narrow]
    );
    assert_eq!(row.cells[2].marks, ['\u{301}']);
    assert_eq!(row.text(), "漢e\u{301}!");
    // The cursor is on the second half of the wide one, and is drawn at the first.
    assert_eq!(window.screen().cursor_at.column, 0);
}

#[test]
fn bytes_may_be_cut_anywhere() {
    let mut window = Window::live();
    for byte in "\x1b[31m漢".bytes() {
        window.hear(StreamSaid::Bytes(vec![byte]));
    }
    let cell = &window.screen().rows[0].cells[0];
    assert_eq!(cell.character, '漢');
    assert_eq!(cell.foreground, Palette::default().ansi[1]);
}

#[test]
fn the_cursor_is_filled_only_where_the_keys_are() {
    let mut window = Window::live();
    let shape = |window: &Window| window.screen().cursor.map(|cursor| cursor.shape);
    assert_eq!(shape(&window), Some(CursorShape::Block));

    window.reads("\x1b[6 q");
    assert_eq!(shape(&window), Some(CursorShape::Beam));
    window.take(TerminalInput::Keys(KeysAt::Elsewhere));
    assert_eq!(shape(&window), Some(CursorShape::Hollow));
    window.take(TerminalInput::Keys(KeysAt::Terminal));
    window.take(TerminalInput::Window(Attention::Behind));
    assert_eq!(shape(&window), Some(CursorShape::Hollow));

    window.reads("\x1b[3;5H\x1b[?25l");
    assert_eq!(shape(&window), None);
    let hidden_at = Place { row: 2, column: 4 };
    assert_eq!(
        window.screen().cursor_at,
        hidden_at,
        "what I compose is drawn there"
    );
}

#[test]
fn the_title_is_the_one_that_the_session_says() {
    let mut window = Window::live();
    window.reads("\x1b]2;live-stream\x07");
    assert_eq!(window.shown().title.as_deref(), Some("live-stream"));
}

#[test]
fn a_question_of_the_program_is_answered() {
    let mut window = Window::live();
    assert_eq!(window.reads("ab\x1b[6n"), window.wrote("\x1b[1;3R"));
    assert_eq!(window.reads("\x1b[c"), window.wrote("\x1b[?6c"));
    // tmux asks for the background, to tell its programs whether it is dark.
    assert_eq!(
        window.reads("\x1b]11;?\x1b\\"),
        window.wrote("\x1b]11;rgb:0e0e/0e0e/1010\x1b\\")
    );
    // It draws in whole updates once it knows that they are understood.
    assert_eq!(window.reads("\x1b[?2026$p"), window.wrote("\x1b[?2026;2$y"));
}

#[test]
fn a_program_hears_nothing_of_the_focus_from_here() {
    let mut window = Window::live();
    assert_eq!(window.reads("\x1b[?1004h"), []);
    assert_eq!(window.take(TerminalInput::Keys(KeysAt::Elsewhere)), []);
    let behind = window.take(TerminalInput::Window(Attention::Behind));
    assert!(matches!(behind[..], [TerminalEvent::Resize { .. }]));
}

#[test]
fn a_paste_is_marked_when_the_program_asked_for_that() {
    let mut window = Window::live();
    let asked = window.take(TerminalInput::Command(TerminalCommand::Paste));
    assert_eq!(asked, [TerminalEvent::PasteAsked]);

    let paste = || TerminalInput::Paste {
        text: "a\nb".to_owned(),
    };
    assert_eq!(window.take(paste()), window.wrote("a\rb"));
    window.reads("\x1b[?2004h");
    assert_eq!(window.take(paste()), window.wrote("\x1b[200~a\nb\x1b[201~"));
}

#[test]
fn the_text_of_an_input_method_is_typed_as_it_is() {
    let mut window = Window::live();
    let text = "ê".to_owned();
    assert_eq!(
        window.take(TerminalInput::Typed { text }),
        window.wrote("ê")
    );
}

#[test]
fn a_drag_selects_and_copies_when_the_program_leaves_the_mouse_to_me() {
    let mut window = Window::live();
    window.reads("one two  \r\nthree");

    assert_eq!(window.mouse(PRESSED, (0, 4)), []);
    window.mouse(MouseDid::Moved, (1, 3));
    window.mouse(RELEASED, (1, 3));
    window.mouse(MouseDid::Moved, (4, 9));

    let screen = window.screen();
    assert_eq!(screen.selected_in(0), Some(4..20));
    assert_eq!(screen.selected_in(1), Some(0..3));
    assert_eq!(screen.selected_in(2), None);
    assert_eq!(window.copied(), copied("two\nthr"));

    // Shift and a click runs it on.
    window.mouse_with(PRESSED, (1, 5), SHIFT);
    assert_eq!(window.copied(), copied("two\nthree"));

    // Typing ends it.
    window.take(key("x", Modifiers::default(), Some("x")));
    assert_eq!(window.screen().selected, None);
    assert_eq!(window.copied(), []);
}

#[test]
fn two_clicks_select_a_word_and_three_a_row() {
    let mut window = Window::live();
    window.reads("one two\r\nthree");
    let clicked = |clicks| MouseDid::Pressed {
        button: MouseButton::Left,
        clicks,
    };

    window.mouse(clicked(2), (0, 5));
    assert_eq!(window.copied(), copied("two"));
    window.mouse(clicked(3), (0, 5));
    assert_eq!(window.copied(), copied("one two"));
    window.mouse(clicked(1), (0, 5));
    assert_eq!(window.copied(), []);

    window.take(TerminalInput::Command(TerminalCommand::SelectAll));
    assert_eq!(window.copied(), copied("one two\nthree"));
}

#[test]
fn the_mouse_is_the_programs_when_it_asks_and_mine_with_shift() {
    let mut window = Window::live();
    window.reads("one two\x1b[?1000h\x1b[?1002h\x1b[?1006h");

    assert_eq!(window.mouse(MouseDid::Moved, (0, 1)), []);
    assert_eq!(window.mouse(PRESSED, (0, 0)), window.wrote("\x1b[<0;1;1M"));
    // The same cell is not said twice, and one beyond the grid is the nearest.
    assert_eq!(window.mouse(MouseDid::Moved, (0, 0)), []);
    assert_eq!(
        window.mouse(MouseDid::Moved, (99, 99)),
        window.wrote("\x1b[<32;20;5M")
    );
    // The button is the program's until I let go of it, whatever I hold by then.
    assert_eq!(
        window.mouse_with(RELEASED, (0, 2), SHIFT),
        window.wrote("\x1b[<4;3;1m")
    );
    assert_eq!(window.copied(), []);

    assert_eq!(window.mouse_with(PRESSED, (0, 0), SHIFT), []);
    assert_eq!(window.mouse_with(MouseDid::Moved, (0, 3), SHIFT), []);
    assert_eq!(window.mouse(RELEASED, (0, 3)), []);
    assert_eq!(window.copied(), copied("one"));
}

#[test]
fn a_wheel_goes_to_the_program() {
    let mut window = Window::live();
    let scrolled = |rows| MouseDid::Scrolled { rows };
    assert_eq!(window.mouse(scrolled(1), (0, 0)), []);

    window.reads("\x1b[?1049h\x1b[?1h");
    assert_eq!(
        window.mouse(scrolled(-2), (0, 0)),
        window.wrote("\x1bOB\x1bOB")
    );

    window.reads("\x1b[?1000h\x1b[?1006h");
    assert_eq!(
        window.mouse(scrolled(1), (1, 1)),
        window.wrote("\x1b[<64;2;2M")
    );
    // One turn is never more than a screen.
    let far = window.mouse(scrolled(i32::MIN), (0, 0));
    assert_eq!(far, window.wrote(&"\x1b[<65;1;1M".repeat(5)));
}

#[test]
fn what_a_session_copies_is_put_on_the_clipboard() {
    let mut window = Window::live();
    assert_eq!(window.reads("\x1b]52;;aGVsbG8=\x07"), copied("hello"));
    // And none of my clipboard is read out to it.
    assert_eq!(window.reads("\x1b]52;c;?\x07"), []);
}

#[test]
fn a_long_burst_leaves_one_screen_and_rows_that_did_not_change_are_the_same() {
    let mut window = Window::live();
    let lines: String = (0..10_000).map(|line| format!("{line}\r\n")).collect();
    window.reads(&lines);
    assert_eq!(window.text(), ["9996", "9997", "9998", "9999", ""]);

    let before = window.screen().rows.clone();
    window.reads("x");
    let same: Vec<_> = before
        .iter()
        .zip(&window.screen().rows)
        .map(|(before, now)| Arc::ptr_eq(before, now))
        .collect();
    assert_eq!(same, [true, true, true, true, false]);
}

#[test]
fn an_update_is_shown_whole_or_after_a_while() {
    let mut window = Window::live();
    let attach = window.attach;
    let bytes = |text: &str| TerminalInput::Stream {
        attach,
        said: StreamSaid::Bytes(text.as_bytes().to_vec()),
    };

    let until = TerminalEvent::WakeAt(at(150));
    assert_eq!(window.take(bytes("\x1b[?2026hone")), [until]);
    assert_eq!(window.text()[0], "");
    assert_eq!(window.take(bytes("two\x1b[?2026l")), []);
    assert_eq!(window.text()[0], "onetwo");

    let events = window.state.handle(bytes("\x1b[?2026h!"), at(1000));
    assert_eq!(events, [TerminalEvent::WakeAt(at(1150))]);
    // The moment of the update before is not the one of this.
    window.state.handle(TerminalInput::Woke, at(1100));
    assert_eq!(window.text()[0], "onetwo");
    window.state.handle(TerminalInput::Woke, at(1150));
    assert_eq!(window.text()[0], "onetwo!");
}

#[test]
fn every_fixture_is_live_and_fills_its_screen() {
    for fixture in Fixture::ALL {
        for size in [size(100, 30), size(40, 8), size(2, 1)] {
            let state = fixture.state(size, at(0));
            let terminal = shown(&state);
            assert_eq!(terminal.stand, Stand::Live, "{fixture:?}");
            assert_eq!(terminal.screen.rows.len(), usize::from(size.rows()));
        }
        let state = fixture.state(size(100, 30), at(0));
        let status = shown(&state).screen.rows[29].text();
        assert!(status.starts_with("[gadgets/live-stream/"), "{status}");
    }
}

#[test]
fn a_timer_that_is_early_is_set_again() {
    let mut state = TerminalState::new();
    state.handle(resized("claude", size(20, 5)), at(0));
    state.handle(show("claude"), at(0));
    let rested = at(0) + attach_after();
    let early = state.handle(TerminalInput::Woke, at(249));
    assert_eq!(early, [TerminalEvent::WakeAt(rested)]);
    let attach = attached(&rest(&mut state));

    let mut window = Window { state, attach };
    window.hear(StreamSaid::Opened);
    window.reads("\x1b[?2026hone");
    let early = window.state.handle(TerminalInput::Woke, at(100));
    assert_eq!(early, [TerminalEvent::WakeAt(at(150))]);
    assert_eq!(window.state.handle(TerminalInput::Woke, at(150)), []);
    assert_eq!(window.text()[0], "one");
}

#[test]
fn a_clock_that_is_set_back_makes_nothing_wait_longer() {
    const HOUR: u64 = 3_600_000;
    let mut state = TerminalState::new();
    state.handle(resized("claude", size(20, 5)), at(HOUR));
    state.handle(show("claude"), at(HOUR));
    let again = state.handle(TerminalInput::Woke, at(0));
    let rested = at(0) + attach_after();
    assert_eq!(again, [TerminalEvent::WakeAt(rested)]);
    let attach = attached(&rest(&mut state));

    let mut window = Window { state, attach };
    window.hear(StreamSaid::Opened);
    let said = StreamSaid::Bytes(b"\x1b[?2026hone".to_vec());
    let bytes = TerminalInput::Stream { attach, said };
    window.state.handle(bytes, at(HOUR));
    let again = window.state.handle(TerminalInput::Woke, at(0));
    assert_eq!(again, [TerminalEvent::WakeAt(at(150))]);
    window.state.handle(TerminalInput::Woke, at(150));
    assert_eq!(window.text()[0], "one");
}

#[test]
fn a_selection_goes_when_a_row_of_it_says_something_else() {
    let mut window = Window::live();
    window.reads("one two\r\nthree\r\nfour");
    let select = |window: &mut Window| {
        window.mouse(PRESSED, (0, 4));
        window.mouse(MouseDid::Moved, (1, 3));
        window.mouse(RELEASED, (1, 3));
    };

    // Another row, and the same text in another colour.
    select(&mut window);
    window.reads("\x1b[3;1HFOUR\x1b[2;1H\x1b[31mthree\x1b[m");
    assert_eq!(window.copied(), copied("two\nthr"));

    window.reads("\x1b[2;1Hthose");
    assert_eq!(window.screen().selected, None);
    assert_eq!(window.copied(), []);
}

#[test]
fn a_selection_moves_along_with_its_rows() {
    let mut window = Window::live();
    window.reads("one\r\ntwo\r\nthree\r\nfour\r\nfive");
    window.mouse(PRESSED, (1, 0));
    window.mouse(MouseDid::Moved, (2, 5));
    window.mouse(RELEASED, (2, 5));

    window.reads("\r\nsix");
    assert_eq!(window.screen().selected_in(0), Some(0..20));
    assert_eq!(window.copied(), copied("two\nthree"));
    // Its first row leaves the screen.
    window.reads("\r\nseven");
    assert_eq!(window.copied(), []);
}

#[test]
fn a_selection_stays_through_a_resize_only_when_its_rows_do() {
    let mut window = Window::live();
    window.reads("one\r\ntwo");
    let select = |window: &mut Window| {
        window.mouse(PRESSED, (0, 0));
        window.mouse(MouseDid::Moved, (1, 3));
        window.mouse(RELEASED, (1, 3));
    };

    select(&mut window);
    window.take(resized("claude", size(20, 8)));
    assert_eq!(window.copied(), copied("one\ntwo"));
    window.take(resized("claude", size(20, 1)));
    assert_eq!(window.screen().selected, None);
    assert_eq!(window.copied(), []);

    window.take(resized("claude", size(20, 5)));
    window.reads("\x1b[2J\x1b[Hone\r\ntwo");
    select(&mut window);
    window.take(resized("claude", size(10, 5)));
    assert_eq!(window.copied(), []);
}

#[test]
fn half_a_wide_character_is_selected_whole() {
    let mut window = Window::live();
    window.reads("a漢字b");
    // From the second half of the first one to the first half of the second one.
    window.mouse(PRESSED, (0, 2));
    window.mouse(MouseDid::Moved, (0, 4));
    window.mouse(RELEASED, (0, 4));
    assert_eq!(window.screen().selected_in(0), Some(1..5));
    assert_eq!(window.copied(), copied("漢字"));

    window.mouse(PRESSED, (0, 1));
    window.mouse(MouseDid::Moved, (0, 2));
    window.mouse(RELEASED, (0, 2));
    assert_eq!(window.screen().selected_in(0), Some(1..3));
    assert_eq!(window.copied(), copied("漢"));
}

#[test]
fn a_row_is_copied_alone_when_a_wide_character_did_not_fit_at_its_end() {
    let mut window = Window::live();
    let first = "a".repeat(19);
    window.reads(&format!("{first}漢"));
    assert_eq!(window.text()[..2], [first.clone(), "漢".to_owned()]);

    window.mouse(PRESSED, (0, 0));
    window.mouse(MouseDid::Moved, (0, 99));
    window.mouse(RELEASED, (0, 99));
    assert_eq!(window.screen().selected_in(0), Some(0..20));
    assert_eq!(window.copied(), copied(&first));

    // The blank there alone is no text, and both rows are one line.
    window.mouse(PRESSED, (0, 19));
    window.mouse(MouseDid::Moved, (0, 99));
    window.mouse(RELEASED, (0, 99));
    assert_eq!(window.copied(), []);
    window.take(TerminalInput::Command(TerminalCommand::SelectAll));
    assert_eq!(window.copied(), copied(&format!("{first}漢")));
}

#[test]
fn a_stream_that_opened_again_has_none_of_the_modes_of_before() {
    let mut window = Window::live();
    window.reads("one\x1b[?1h\x1b[?2004h\x1b[?1000h\x1b[?1006h");
    let up = || key("up", Modifiers::default(), None);
    assert_eq!(window.take(up()), window.wrote("\x1bOA"));

    let reason = "the daemon went away".to_owned();
    window.hear(StreamSaid::Lost { reason });
    window.hear(StreamSaid::Opened);
    assert_eq!(window.text()[0], "one");
    assert_eq!(window.take(up()), window.wrote("\x1b[A"));
    let text = "a".to_owned();
    assert_eq!(
        window.take(TerminalInput::Paste { text }),
        window.wrote("a")
    );
    assert_eq!(window.mouse(PRESSED, (0, 0)), []);
}

#[test]
fn a_program_hears_of_each_button_that_is_let_go() {
    let mut window = Window::live();
    window.reads("\x1b[?1002h\x1b[?1006h");
    let right = MouseButton::Right;
    let right_pressed = MouseDid::Pressed {
        button: right,
        clicks: 1,
    };
    let right_released = MouseDid::Released { button: right };

    window.mouse(PRESSED, (0, 0));
    assert_eq!(
        window.mouse(right_pressed, (0, 0)),
        window.wrote("\x1b[<2;1;1M")
    );
    assert_eq!(window.mouse(RELEASED, (0, 0)), window.wrote("\x1b[<0;1;1m"));
    assert_eq!(
        window.mouse(MouseDid::Moved, (0, 1)),
        window.wrote("\x1b[<34;2;1M")
    );
    assert_eq!(
        window.mouse(right_released, (0, 1)),
        window.wrote("\x1b[<2;2;1m")
    );
    assert_eq!(window.mouse(MouseDid::Moved, (0, 2)), []);

    window.mouse(PRESSED, (0, 0));
    window.mouse(right_pressed, (0, 0));
    let leaves = window.take(show("shell"));
    let released = [window.wrote("\x1b[<0;1;1m"), window.wrote("\x1b[<2;1;1m")];
    assert_eq!(leaves[..2], released.concat());
}

#[test]
fn only_text_for_the_clipboard_itself_is_put_there() {
    let mut window = Window::live();
    assert_eq!(window.reads("\x1b]52;c;aGVsbG8=\x07"), copied("hello"));
    for elsewhere in ["p", "s"] {
        assert_eq!(
            window.reads(&format!("\x1b]52;{elsewhere};aGVsbG8=\x07")),
            []
        );
    }
    assert_eq!(window.reads("\x1b]52;c;\x07"), []);
}

#[test]
fn what_a_session_last_wrote_is_shown_when_its_stream_stops_in_an_update() {
    let reason = "the daemon went away".to_owned();
    for stops in [
        StreamSaid::Ended(End::SessionEnded),
        StreamSaid::Lost { reason },
    ] {
        let mut window = Window::live();
        // The question in it has no one left to answer.
        window.reads("\x1b[?2026hbye\x1b[6n");
        assert_eq!(window.text()[0], "");
        assert_eq!(window.hear(stops), []);
        assert_eq!(window.text()[0], "bye");
        assert_eq!(window.state.handle(TerminalInput::Woke, at(150)), []);
    }
}

#[test]
fn a_wheel_says_nothing_of_shift() {
    let mut window = Window::live();
    window.reads("\x1b[?1000h\x1b[?1006h");
    let up = MouseDid::Scrolled { rows: 1 };
    let held = Modifiers {
        control: true,
        ..SHIFT
    };
    assert_eq!(
        window.mouse_with(up, (0, 0), SHIFT),
        window.wrote("\x1b[<64;1;1M")
    );
    assert_eq!(
        window.mouse_with(up, (0, 0), held),
        window.wrote("\x1b[<80;1;1M")
    );
}

#[test]
fn every_terminal_of_the_window_has_the_size_of_text_that_i_chose() {
    let mut window = Window::live();
    let named = |key| command_for(COMMANDS, key, Focus::Commands).expect("it runs a command");
    let zoom = |window: &Window| window.shown().zoom.percent();
    assert_eq!(zoom(&window), 100);

    let larger = window.take(TerminalInput::Command(named("cmd-=")));
    assert_eq!(zoom(&window), 110);
    let chosen = Zoom::try_from(110).unwrap();
    assert_eq!(larger, [TerminalEvent::Zoomed(chosen)]);
    window.take(show("another"));
    assert_eq!(zoom(&window), 110);

    window.take(TerminalInput::Command(named("cmd--")));
    window.take(TerminalInput::Command(named("cmd--")));
    assert_eq!(zoom(&window), 90);
    window.take(TerminalInput::Command(named("cmd-0")));
    assert_eq!(zoom(&window), 100);
}

#[test]
fn a_window_starts_on_the_size_of_text_that_was_kept_and_says_only_another_one() {
    let zoom = Zoom::try_from(200).unwrap();
    let mut state = TerminalState::with_config(TerminalConfig {
        zoom,
        ..TerminalConfig::default()
    });
    state.handle(show("claude"), at(0));
    assert_eq!(shown(&state).zoom, zoom);
    // It is the largest.
    let larger = TerminalInput::Command(TerminalCommand::ZoomIn);
    assert_eq!(state.handle(larger, at(0)), []);
}

/// `claude` at the left and `shell` at the right, both live, with the keys in `claude`.
fn beside_each_other() -> (Window, AttachId) {
    let mut window = Window::live();
    window.take(show_all(&["claude", "shell"], "claude"));
    window.take(resized("shell", size(30, 6)));
    let shell = attached(&rest(&mut window.state));
    let said = StreamSaid::Opened;
    let attach = shell;
    window.take(TerminalInput::Stream { attach, said });
    (window, shell)
}

#[test]
fn each_session_in_sight_has_the_size_of_its_own_pane_and_both_give_way_together() {
    let (mut window, shell) = beside_each_other();
    let claude = window.attach;
    let sizes = |events: Vec<TerminalEvent>| {
        let told = events.into_iter().map(|event| match event {
            TerminalEvent::Resize {
                attach,
                size,
                weight,
            } => (attach, (size, weight)),
            event => panic!("a size, and nothing else: {event:?}"),
        });
        told.collect::<BTreeMap<_, _>>()
    };
    let sizes = |events| {
        let mut told = sizes(events);
        (told.remove(&claude), told.remove(&shell))
    };

    let behind = window.take(TerminalInput::Window(Attention::Behind));
    let gives_way = |columns, rows| Some((size(columns, rows), SizeWeight::GivesWay));
    assert_eq!(sizes(behind), (gives_way(20, 5), gives_way(30, 6)));
    window.take(TerminalInput::Window(Attention::InFront));

    // Going to the other one leaves both as large as they are.
    let goes = window.take(show_all(&["claude", "shell"], "shell"));
    assert_eq!(goes, []);
    let shell_alone = window.take(show("shell"));
    assert_eq!(sizes(shell_alone), (gives_way(20, 5), None));
}

#[test]
fn what_i_type_goes_to_the_one_i_am_at_and_the_other_one_is_read_as_it_writes() {
    let (mut window, shell) = beside_each_other();
    let said = StreamSaid::Bytes(b"$ make".to_vec());
    window.take(TerminalInput::Stream {
        attach: shell,
        said,
    });
    window.reads("hello");
    let in_sight = |window: &Window| {
        let terminals = window.state.view().in_sight.iter();
        let shown = terminals.map(|it| (it.screen.rows[0].text(), it.screen.cursor));
        shown
            .map(|(text, cursor)| (text, cursor.unwrap().shape))
            .collect::<Vec<_>>()
    };
    let shown = |claude, shell| [("hello".to_owned(), claude), ("$ make".to_owned(), shell)];
    let (filled, hollow) = (CursorShape::Block, CursorShape::Hollow);
    assert_eq!(in_sight(&window), shown(filled, hollow));

    let typed = || TerminalInput::Typed {
        text: "x".to_owned(),
    };
    assert_eq!(window.take(typed()), window.wrote("x"));
    window.take(show_all(&["claude", "shell"], "shell"));
    assert_eq!(in_sight(&window), shown(hollow, filled));
    let to_the_shell = TerminalEvent::Write {
        attach: shell,
        bytes: b"x".to_vec(),
    };
    assert_eq!(window.take(typed()), [to_the_shell]);
}

#[test]
fn the_mouse_is_heard_by_the_terminal_that_it_is_over() {
    let (mut window, _) = beside_each_other();
    window.take(show_all(&["claude", "shell"], "shell"));
    window.reads("\x1b[?1000h\x1b[?1006h");
    let scrolled = window.mouse(MouseDid::Scrolled { rows: 1 }, (0, 0));
    assert_eq!(scrolled, window.wrote("\x1b[<64;1;1M"));
    assert_eq!(shown(&window.state).session, SessionId::from("shell"));
}
