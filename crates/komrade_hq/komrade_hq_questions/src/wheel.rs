//! What the wheel and two fingers do in the Briefing: one gesture goes on by one question at most.
//!
//! A trackpad says when the fingers came down, and what comes after they left is of the same gesture. The wheel of a mouse
//! says nothing, so there a gesture is over once it rested.

use chrono::TimeDelta;
use komrade_hq_shell::Timestamp;

/// So far on the screen, in hundredths of a pixel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Distance(i32);

impl Distance {
    pub const NONE: Self = Self(0);

    pub fn of_pixels(pixels: f32) -> Self {
        // What is out of the range of the number ends at its limit.
        Self((pixels * 100.) as i32)
    }

    pub fn as_pixels(self) -> f32 {
        self.0 as f32 / 100.
    }

    const fn whole(pixels: i32) -> Self {
        Self(pixels * 100)
    }

    fn size(self) -> i64 {
        i64::from(self.0).abs()
    }

    fn and(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    /// How far the question follows a gesture that went this far: a little less, and the other way.
    fn followed(self) -> Self {
        Self(self.0 / -5 * 3)
    }
}

/// How far a gesture goes before it brings another question.
const GOES_ON_AFTER: Distance = Distance::whole(40);

/// After how long without a turn the next one is of another gesture, and how long after a question went the next one can.
const RESTS_AFTER: TimeDelta = TimeDelta::milliseconds(140);
const NEXT_AFTER: TimeDelta = TimeDelta::milliseconds(350);

/// What a turn is at least to be a new push into the end of the gesture before.
const PUSH: Distance = Distance::whole(24);

/// One turn of the wheel, or of two fingers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    /// How far. What is below comes into sight with a positive one.
    pub by: Distance,
    pub fingers: Fingers,
    pub question: Taller,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Fingers {
    /// They came down on the trackpad.
    Down,
    /// They move, or left, or there are none.
    #[default]
    NotSaid,
}

/// Whether the question has more to show in the direction of a turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Taller {
    HasMore,
    #[default]
    ShowsAll,
}

/// What a turn does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Does {
    Nothing,
    /// The question scrolls by so much.
    Scrolls(Distance),
    /// The question follows, and is so far from its place now.
    Follows(Distance),
    Next,
    Previous,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Wheel {
    gesture: Option<Gesture>,
    /// When it last brought another question.
    went_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Gesture {
    is: Is,
    of: Of,
    turned_at: Timestamp,
    /// The strongest turn of it, and the weakest since.
    peak: i64,
    low: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    /// It scrolls the question, and never goes on to another one.
    Scrolling,
    /// It went so far.
    Moving(Distance),
    /// It brought another question, and does nothing more.
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    Fingers,
    Wheel,
}

impl Wheel {
    pub(crate) fn turn(&mut self, turn: Turn, now: Timestamp) -> Does {
        let strength = turn.by.size();
        let mut gesture = match self.gesture {
            Some(gesture) if !self.begins(gesture, turn, now) => gesture,
            _ => Gesture {
                is: match turn.question {
                    Taller::HasMore => Is::Scrolling,
                    Taller::ShowsAll => Is::Moving(Distance::NONE),
                },
                of: match turn.fingers {
                    Fingers::Down => Of::Fingers,
                    Fingers::NotSaid => Of::Wheel,
                },
                turned_at: now,
                peak: 0,
                low: 0,
            },
        };
        // The fingers can lie still for a while before they say where they go.
        if gesture.peak == 0 {
            gesture.is = match turn.question {
                Taller::HasMore => Is::Scrolling,
                Taller::ShowsAll => Is::Moving(Distance::NONE),
            };
        }
        gesture.turned_at = now;
        if strength >= gesture.peak {
            (gesture.peak, gesture.low) = (strength, strength);
        } else {
            gesture.low = gesture.low.min(strength);
        }
        let does = match gesture.is {
            Is::Scrolling => Does::Scrolls(turn.by),
            Is::Done => Does::Nothing,
            Is::Moving(so_far) => {
                let so_far = so_far.and(turn.by);
                gesture.is = Is::Moving(so_far);
                if so_far.size() < GOES_ON_AFTER.size() {
                    Does::Follows(so_far.followed())
                } else if self.can_go(now) {
                    gesture.is = Is::Done;
                    (gesture.peak, gesture.low) = (strength, strength);
                    self.went_at = Some(now);
                    if so_far > Distance::NONE {
                        Does::Next
                    } else {
                        Does::Previous
                    }
                } else {
                    Does::Nothing
                }
            }
        };
        self.gesture = Some(gesture);
        does
    }

    /// Whether `turn` is the first one of another gesture than `gesture`.
    fn begins(&self, gesture: Gesture, turn: Turn, now: Timestamp) -> bool {
        if turn.fingers == Fingers::Down {
            return true;
        }
        let strength = turn.by.size();
        let rested = is_over(gesture.turned_at, RESTS_AFTER, now);
        // It fell below a third of what it was, and then rises to two and a half times that.
        let came_down = gesture.low * 3 < gesture.peak;
        let is_pushed = came_down && strength > PUSH.size() && strength * 2 > gesture.low * 5;
        match (gesture.of, gesture.is) {
            // The fingers may have stopped, and not left.
            (Of::Fingers, _) => rested && self.can_go(now) && gesture.is == Is::Done,
            (Of::Wheel, Is::Moving(_)) => rested && self.can_go(now),
            (Of::Wheel, Is::Scrolling | Is::Done) => (rested || is_pushed) && self.can_go(now),
        }
    }

    fn can_go(&self, now: Timestamp) -> bool {
        self.went_at.is_none_or(|at| is_over(at, NEXT_AFTER, now))
    }
}

/// Whether `span` is over since then. A clock that was set back holds the wheel for no longer than it should.
fn is_over(since: Timestamp, span: TimeDelta, now: Timestamp) -> bool {
    now < since || now - since > span
}
