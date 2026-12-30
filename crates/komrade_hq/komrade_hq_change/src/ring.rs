//! The ring of the stamps: where its parts are, which way a move of the mouse means, and how it goes from the press that
//! opens it to the choice that closes it.
//!
//! `docs/specs/domains/hq.md` describes it. It knows no code and sets nothing: what I chose is a [`Choice`], and the rest of
//! the change does with it what the letter of that does.

use std::time::Duration;

use komrade_review_api::StampKind;

use crate::state::ChangeCommand;

/// How long the button is down before the ring is drawn.
pub const DRAWN_AFTER: Duration = Duration::from_millis(170);

/// The band, from its inner edge to its outer one, from the middle.
pub const BAND: (f32, f32) = (46., 84.);
/// Where the near end of the word of the chosen one is, from the middle, and how high the word is.
pub const WORD_FROM: f32 = 94.;
pub const WORD_HEIGHT: f32 = 24.;
/// How far the circle reaches around the place where I pressed.
pub const CIRCLE: f32 = 15.;
/// How far the mouse is from where I pressed when it goes a way.
pub const COUNTS_FROM: f32 = 14.;
/// The middle of the row under the ring, below the middle of that, and how high the row is.
pub const ROW_BELOW: f32 = 133.;
pub const ROW_HEIGHT: f32 = 26.;
/// What stays free between the ring and an edge of the window.
pub const FREE_AT_THE_EDGE: i32 = 8;

/// A place in the window, or the way from one to another, in whole points: to the right and down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowPoint {
    pub x: i32,
    pub y: i32,
}

impl WindowPoint {
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    fn from(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    /// To the right and down.
    fn across_and_down(self) -> (f32, f32) {
        (self.x as f32, self.y as f32)
    }
}

/// One of the eight ways on the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Up,
    UpRight,
    Right,
    DownRight,
    Down,
    DownLeft,
    Left,
    UpLeft,
}

impl Way {
    /// All of them, clockwise from the top.
    pub const ALL: [Self; 8] = [
        Self::Up,
        Self::UpRight,
        Self::Right,
        Self::DownRight,
        Self::Down,
        Self::DownLeft,
        Self::Left,
        Self::UpLeft,
    ];

    /// The one that the mouse goes when it moved by `moved` since the press. None while it is still in the middle.
    pub fn of(moved: WindowPoint) -> Option<Self> {
        let (x, y) = moved.across_and_down();
        (x.hypot(y) >= COUNTS_FROM).then(|| Self::towards(moved))
    }

    /// The nearest one to where `to` is from the middle.
    fn towards(to: WindowPoint) -> Self {
        let along = |way: &Self| {
            let ((x, y), (across, down)) = (to.across_and_down(), way.direction());
            x * across + y * down
        };
        let mut nearest = Self::Up;
        for way in Self::ALL {
            if along(&way) > along(&nearest) {
                nearest = way;
            }
        }
        nearest
    }

    /// How far one point in its direction goes to the right and down.
    pub fn direction(self) -> (f32, f32) {
        let aslant = std::f32::consts::FRAC_1_SQRT_2;
        match self {
            Self::Up => (0., -1.),
            Self::UpRight => (aslant, -aslant),
            Self::Right => (1., 0.),
            Self::DownRight => (aslant, aslant),
            Self::Down => (0., 1.),
            Self::DownLeft => (-aslant, aslant),
            Self::Left => (-1., 0.),
            Self::UpLeft => (-aslant, -aslant),
        }
    }

    /// The stamp that always lies there.
    pub fn stamp(self) -> StampKind {
        match self {
            Self::Up => StampKind::Why,
            Self::UpRight => StampKind::Test,
            Self::Right => StampKind::Keep,
            Self::DownRight => StampKind::Rename,
            Self::Down => StampKind::Bad,
            Self::DownLeft => StampKind::Overdone,
            Self::Left => StampKind::Delete,
            Self::UpLeft => StampKind::Move,
        }
    }
}

/// What lies in the row under the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InRow {
    ProveIt,
    TakeOff,
    MyWords,
    Voice,
}

impl Choice {
    /// What its letter runs.
    pub(crate) fn command(self) -> ChangeCommand {
        match self {
            Self::Way(way) => ChangeCommand::Stamp { kind: way.stamp() },
            Self::InRow(InRow::ProveIt) => ChangeCommand::Stamp {
                kind: StampKind::ProveIt,
            },
            Self::InRow(InRow::TakeOff) => ChangeCommand::TakeOff,
            Self::InRow(InRow::MyWords) => ChangeCommand::WriteWords,
            Self::InRow(InRow::Voice) => ChangeCommand::Speak,
        }
    }
}

impl InRow {
    /// All of them, from the left.
    pub const ALL: [Self; 4] = [Self::ProveIt, Self::TakeOff, Self::MyWords, Self::Voice];
}

/// What I choose with the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Way(Way),
    InRow(InRow),
}

/// How the ring opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opens {
    /// What tells it from the ring before it.
    pub key: u64,
    /// Where I pressed the button.
    pub pressed: WindowPoint,
    /// How large the window is.
    pub window: WindowPoint,
    /// How wide the widest word of a way is.
    pub longest_word: i32,
}

/// Whether a button of the mouse is down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Down,
    Up,
}

/// What happens to the ring while it is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingInput {
    /// [`DRAWN_AFTER`] passed since the ring `key` opened.
    Drawn { key: u64 },
    /// The mouse is at `to` now, and `button` says whether one of its buttons is down.
    Moved { to: WindowPoint, button: Button },
    /// I let go of the button at `at`.
    Released { at: WindowPoint },
    /// I pressed a button at `at` while it was left open.
    Clicked { at: WindowPoint },
    /// It closes, and nothing is done.
    Close,
}

/// What becomes of the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Comes {
    /// It closes, and this is done.
    Chose(Choice),
    Stays,
    /// It closes, and nothing is done.
    Closes,
}

/// The ring from the press that opens it on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ring {
    opened: Opens,
    middle: WindowPoint,
    drawn: Drawn,
    phase: Phase,
}

/// Whether I see the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drawn {
    NotYet,
    Is,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The button is down.
    Held(Option<Way>),
    /// I let go of it in the middle, before the ring was drawn.
    Open(Option<Choice>),
}

impl Ring {
    /// The one that opens as `opened` says, with the button down.
    pub(crate) fn new(opened: Opens) -> Self {
        Self {
            opened,
            middle: middle_for(opened.pressed, opened.window, opened.longest_word),
            drawn: Drawn::NotYet,
            phase: Phase::Held(None),
        }
    }

    /// How it opened.
    pub fn opened(&self) -> Opens {
        self.opened
    }

    /// Where I pressed. The circle stays there, and a way counts from there.
    pub fn pressed(&self) -> WindowPoint {
        self.opened.pressed
    }

    /// The middle of the band, which is where I pressed when there is room for the ring around that.
    pub fn middle(&self) -> WindowPoint {
        self.middle
    }

    /// Whether the circle where I pressed is drawn: only while it is whole in the hole of the band. Near an edge of the window
    /// it would lie on that.
    pub fn has_the_circle(&self) -> bool {
        let (x, y) = self.pressed().from(self.middle).across_and_down();
        x.hypot(y) + CIRCLE <= BAND.0
    }

    /// Whether it is drawn.
    pub fn is_drawn(&self) -> bool {
        self.drawn == Drawn::Is
    }

    /// Whether the button that opened it is down.
    pub fn is_held(&self) -> bool {
        matches!(self.phase, Phase::Held(_))
    }

    /// What I would choose now.
    pub fn chosen(&self) -> Option<Choice> {
        match self.phase {
            Phase::Held(way) => way.map(Choice::Way),
            Phase::Open(chosen) => chosen,
        }
    }

    pub(crate) fn handle(&mut self, input: RingInput) -> Comes {
        match input {
            RingInput::Drawn { key } => {
                if key == self.opened.key {
                    self.drawn = Drawn::Is;
                }
                Comes::Stays
            }
            // Nobody heard that I let go, so nobody knows where: another app came to the front, for example.
            RingInput::Moved {
                button: Button::Up, ..
            } if self.is_held() => Comes::Closes,
            RingInput::Moved { to, .. } => {
                self.phase = self.phase_at(to);
                Comes::Stays
            }
            RingInput::Released { at } => self.released(at),
            RingInput::Clicked { at } => self.under(at).map_or(Comes::Closes, Comes::Chose),
            RingInput::Close => Comes::Closes,
        }
    }

    /// Whether another part of it is chosen with the mouse at `to`.
    pub fn changes_at(&self, to: WindowPoint) -> bool {
        self.phase_at(to) != self.phase
    }

    /// While the button is down only the way counts, and after that what the mouse is on.
    fn phase_at(&self, at: WindowPoint) -> Phase {
        match self.phase {
            Phase::Held(_) => Phase::Held(Way::of(at.from(self.pressed()))),
            Phase::Open(_) => Phase::Open(self.under(at)),
        }
    }

    fn released(&mut self, at: WindowPoint) -> Comes {
        match (self.phase_at(at), self.drawn) {
            (Phase::Held(Some(way)), _) => Comes::Chose(Choice::Way(way)),
            // I saw it, and went back.
            (Phase::Held(None), Drawn::Is) => Comes::Closes,
            (Phase::Held(None), Drawn::NotYet) => {
                self.phase = Phase::Open(self.under(at));
                self.drawn = Drawn::Is;
                Comes::Stays
            }
            (Phase::Open(_), _) => Comes::Stays,
        }
    }

    /// What is drawn at `at`.
    fn under(&self, at: WindowPoint) -> Option<Choice> {
        let at = at.from(self.middle);
        let (x, y) = at.across_and_down();
        let (inner, outer) = BAND;
        if (inner..=outer).contains(&x.hypot(y)) {
            return Some(Choice::Way(Way::towards(at)));
        }
        if (y - ROW_BELOW).abs() > ROW_HEIGHT / 2. || x < -outer {
            return None;
        }
        let each = 2. * outer / InRow::ALL.len() as f32;
        let mut in_row = InRow::ALL.into_iter().zip(1_u8..);
        let it = in_row.find(|(_, nth)| x + outer < each * f32::from(*nth));
        it.map(|(it, _)| Choice::InRow(it))
    }
}

/// Where the middle of a ring is that opens at `pressed`: as near to that as there is room in `window` for all of it, with
/// the widest word at either side and the row under it.
fn middle_for(pressed: WindowPoint, window: WindowPoint, longest_word: i32) -> WindowPoint {
    let beside = WORD_FROM as i32 + longest_word;
    let above = (WORD_FROM + WORD_HEIGHT) as i32;
    let below = (ROW_BELOW + ROW_HEIGHT / 2.) as i32;
    WindowPoint {
        x: within(pressed.x, beside, window.x - beside),
        y: within(pressed.y, above, window.y - below),
    }
}

/// The nearest to `at` that is between the edges, which are `from` and `to` without what stays free there. In the middle of
/// them when there is too little room.
fn within(at: i32, from: i32, to: i32) -> i32 {
    let (from, to) = (from + FREE_AT_THE_EDGE, to - FREE_AT_THE_EDGE);
    match from <= to {
        true => at.clamp(from, to),
        false => i32::midpoint(from, to),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: WindowPoint = WindowPoint { x: 1440, y: 860 };
    const LONGEST: i32 = 70;
    /// The middle of the row under the ring.
    const ROW: i32 = ROW_BELOW as i32;
    const PRESSED: WindowPoint = WindowPoint { x: 700, y: 400 };

    fn pressed_at(x: i32, y: i32) -> Ring {
        Ring::new(Opens {
            key: 1,
            pressed: WindowPoint::new(x, y),
            window: WINDOW,
            longest_word: LONGEST,
        })
    }

    fn away(ring: &Ring, x: i32, y: i32) -> WindowPoint {
        WindowPoint::new(ring.pressed().x + x, ring.pressed().y + y)
    }

    fn moves(ring: &mut Ring, x: i32, y: i32) -> Option<Choice> {
        let to = away(ring, x, y);
        let button = match ring.is_held() {
            true => Button::Down,
            false => Button::Up,
        };
        assert_eq!(ring.handle(RingInput::Moved { to, button }), Comes::Stays);
        ring.chosen()
    }

    fn lets_go(ring: &mut Ring, x: i32, y: i32) -> Comes {
        let at = away(ring, x, y);
        ring.handle(RingInput::Released { at })
    }

    #[test]
    fn each_stamp_lies_where_the_table_of_the_keys_says() {
        let stamps = Way::ALL.map(Way::stamp);
        let clockwise = [
            StampKind::Why,
            StampKind::Test,
            StampKind::Keep,
            StampKind::Rename,
            StampKind::Bad,
            StampKind::Overdone,
            StampKind::Delete,
            StampKind::Move,
        ];
        assert_eq!(stamps, clockwise);
    }

    #[test]
    fn a_way_counts_from_14_points_and_however_far_i_go() {
        for (x, y) in [(0, 0), (0, -13), (13, 0), (9, 9)] {
            assert_eq!(Way::of(WindowPoint::new(x, y)), None, "{x}, {y}");
        }
        assert_eq!(Way::of(WindowPoint::new(0, -14)), Some(Way::Up));
        assert_eq!(Way::of(WindowPoint::new(10, 10)), Some(Way::DownRight));
        for far in [65., 133., 2_000.] {
            for way in Way::ALL {
                let (across, down) = way.direction();
                let moved = WindowPoint::new((across * far) as i32, (down * far) as i32);
                assert_eq!(Way::of(moved), Some(way));
            }
        }
    }

    #[test]
    fn each_way_is_an_eighth_of_the_circle() {
        for degrees in 0..360_u16 {
            let angle = (f32::from(degrees) + 0.25).to_radians();
            let (across, down) = (5_000. * angle.sin(), -5_000. * angle.cos());
            let went = Way::of(WindowPoint::new(across as i32, down as i32));
            // Up is from 22.5 degrees before the top to 22.5 after it.
            let nth = usize::from((4 * degrees + 1 + 90) / 180) % 8;
            assert_eq!(went, Some(Way::ALL[nth]), "{degrees}");
        }
    }

    #[test]
    fn a_quick_move_chooses_before_the_ring_is_drawn() {
        let mut ring = pressed_at(PRESSED.x, PRESSED.y);
        assert!(!ring.is_drawn());
        let comes = lets_go(&mut ring, -30, 4);
        assert_eq!(comes, Comes::Chose(Choice::Way(Way::Left)));
    }

    #[test]
    fn a_long_move_down_is_bad_also_over_the_row() {
        let mut ring = pressed_at(PRESSED.x, PRESSED.y);
        let chosen = moves(&mut ring, -40, ROW);
        assert_eq!(chosen, Some(Choice::Way(Way::Down)));
    }

    #[test]
    fn back_in_the_middle_letting_go_sets_nothing() {
        let mut ring = pressed_at(PRESSED.x, PRESSED.y);
        ring.handle(RingInput::Drawn { key: 1 });
        assert!(ring.is_drawn());
        assert_eq!(moves(&mut ring, 60, 0), Some(Choice::Way(Way::Right)));
        assert_eq!(moves(&mut ring, 5, 0), None);
        assert_eq!(lets_go(&mut ring, 5, 0), Comes::Closes);
    }

    #[test]
    fn a_move_with_no_button_down_ends_a_ring_that_was_held_and_chooses_nothing() {
        let mut ring = pressed_at(PRESSED.x, PRESSED.y);
        moves(&mut ring, 60, 0);
        let to = away(&ring, -60, 0);
        let button = Button::Up;
        assert_eq!(ring.handle(RingInput::Moved { to, button }), Comes::Closes);
    }

    #[test]
    fn the_time_of_the_ring_before_it_draws_no_other() {
        let mut ring = pressed_at(PRESSED.x, PRESSED.y);
        ring.handle(RingInput::Drawn { key: 0 });
        assert!(!ring.is_drawn());
    }

    #[test]
    fn a_short_press_leaves_it_open_for_a_click_on_what_is_drawn() {
        let mut ring = pressed_at(PRESSED.x, PRESSED.y);
        assert_eq!(lets_go(&mut ring, 0, 0), Comes::Stays);
        assert!(ring.is_drawn(), "there is nothing to wait for");

        let on = |x, y| {
            let at = away(&ring, x, y);
            { ring }.handle(RingInput::Clicked { at })
        };
        assert_eq!(on(0, -65), Comes::Chose(Choice::Way(Way::Up)));
        assert_eq!(on(-46, 46), Comes::Chose(Choice::Way(Way::DownLeft)));
        for (it, x) in InRow::ALL.into_iter().zip([-63, -21, 21, 63]) {
            assert_eq!(on(x, ROW), Comes::Chose(Choice::InRow(it)));
        }
        for (x, y) in [(0, 0), (30, 0), (0, -90), (90, ROW), (-90, ROW)] {
            assert_eq!(on(x, y), Comes::Closes, "{x}, {y}");
        }
    }

    #[test]
    fn while_it_is_open_the_mouse_chooses_what_it_is_on() {
        let mut ring = pressed_at(PRESSED.x, PRESSED.y);
        lets_go(&mut ring, 0, 0);
        assert_eq!(moves(&mut ring, 30, 0), None, "in the open middle");
        assert_eq!(moves(&mut ring, 60, 0), Some(Choice::Way(Way::Right)));
        assert_eq!(moves(&mut ring, 60, ROW), Some(Choice::InRow(InRow::Voice)));
    }

    #[test]
    fn with_room_around_it_the_middle_is_where_i_pressed() {
        assert_eq!(pressed_at(PRESSED.x, PRESSED.y).middle(), PRESSED);
    }

    #[test]
    fn at_an_edge_all_of_it_moves_in_and_the_way_still_counts_from_where_i_pressed() {
        let beside = 94 + LONGEST + FREE_AT_THE_EDGE;
        for (x, y) in [(0, 0), (1440, 860), (3, 855), (1430, 2)] {
            let mut ring = pressed_at(x, y);
            let middle = ring.middle();
            assert!(middle.x >= beside && middle.x <= WINDOW.x - beside);
            assert!(middle.y - 118 >= FREE_AT_THE_EDGE);
            let end_of_the_row = middle.y + 146;
            assert!(end_of_the_row <= WINDOW.y - FREE_AT_THE_EDGE);
            assert_eq!(ring.pressed(), WindowPoint::new(x, y));
            let chosen = moves(&mut ring, -20, 0);
            assert_eq!(chosen, Some(Choice::Way(Way::Left)));
        }
    }

    #[test]
    fn in_a_window_that_is_too_small_it_is_in_the_middle_of_that() {
        let ring = Ring::new(Opens {
            window: WindowPoint::new(200, 240),
            ..pressed_at(10, 10).opened()
        });
        assert_eq!(ring.middle(), WindowPoint::new(100, 106));
    }

    #[test]
    fn the_circle_is_there_while_it_is_whole_in_the_hole() {
        let least = 94 + LONGEST + FREE_AT_THE_EDGE;
        for (x, is_there) in [
            (700, true),
            (least - 31, true),
            (least - 32, false),
            (10, false),
        ] {
            assert_eq!(pressed_at(x, 400).has_the_circle(), is_there, "{x}");
        }
    }
}
