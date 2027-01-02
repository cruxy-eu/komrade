//! The shade that says that lines go on to the side of their box.

use std::ops::Range;

use gpui::{
    Bounds, Hsla, Pixels, canvas, fill, linear_color_stop, linear_gradient, point, prelude::*, px,
    size,
};

/// How wide the shade is.
const SHADE: Pixels = px(28.);

/// A shade at the side of a box that what is in it goes on to. It is as large as what is in the box, and `ground` is the
/// colour of the box.
pub fn fades_where_it_goes_on(ground: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |lines, (), window, _| {
            let room = window.content_mask().bounds;
            let sides = Sides::of(lines.left()..lines.right(), room.left()..room.right());
            let shaded = |left, angle| {
                let at = point(left, lines.top());
                let from = linear_color_stop(ground, 0.);
                let to = linear_color_stop(ground.opacity(0.), 1.);
                let wide = size(SHADE, lines.size.height);
                fill(Bounds::new(at, wide), linear_gradient(angle, from, to))
            };
            if sides.left {
                window.paint_quad(shaded(room.left(), 90.));
            }
            if sides.right {
                window.paint_quad(shaded(room.right() - SHADE, 270.));
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The sides at which lines go on out of their box.
#[derive(Debug, PartialEq, Eq)]
struct Sides {
    left: bool,
    right: bool,
}

impl Sides {
    fn of(lines: Range<Pixels>, room: Range<Pixels>) -> Self {
        Self {
            left: lines.start < room.start,
            right: lines.end > room.end,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_goes_on_at_the_sides_that_it_is_scrolled_from_or_too_wide_for() {
        let room = px(10.)..px(110.);
        let of = |start, end| {
            let sides = Sides::of(px(start)..px(end), room.clone());
            (sides.left, sides.right)
        };
        assert_eq!(of(20., 100.), (false, false));
        assert_eq!(of(20., 300.), (false, true));
        assert_eq!(of(-50., 200.), (true, true));
        assert_eq!(of(-180., 100.), (true, false));
    }
}
