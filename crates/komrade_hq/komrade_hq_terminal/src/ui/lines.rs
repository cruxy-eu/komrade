//! The characters that are drawn and not written: the lines of a box, and blocks.
//!
//! A font makes them as high as its own line, and a row here is higher: a box would have gaps between its rows. So are the
//! separators of a prompt, whose arrows would leave a step above and below them.

/// How heavy an arm of a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Weight {
    Light,
    Heavy,
}

/// The arms of a line, each from the middle of its cell to the end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Arms {
    pub up: Option<Weight>,
    pub right: Option<Weight>,
    pub down: Option<Weight>,
    pub left: Option<Weight>,
}

/// A side of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Up,
    Right,
    Down,
    Left,
}

/// One line of a character that has a double one. The middle of its cell is a square of three by three lines: a double
/// line runs through the outer two, and a light one through the one between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rail {
    /// The side of the cell that it runs to.
    pub to: Side,
    /// Which of the three it is, from the top or from the left.
    pub across: u8,
    /// How many of the three it leaves out, from the side of the square that is farthest from where it runs to.
    pub from: u8,
}

/// The way that a dashed line runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Along {
    Row,
    Column,
}

/// A line from one corner of the cell to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Diagonal {
    /// From the lower left to the upper right.
    Rising,
    Falling,
}

/// A part of a cell, in eighths of it from its left and its top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Part {
    pub left: u8,
    pub top: u8,
    pub right: u8,
    pub bottom: u8,
}

/// A point of a cell, as parts of its width and its height from its left and its top.
pub(super) type At = (f32, f32);

/// One step along the edge of a separator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Step {
    Line(At),
    /// A bend that leaves towards the first point of `by` and arrives from the second one.
    Bend {
        by: [At; 2],
        to: At,
    },
}

/// What is drawn of a separator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Inked {
    /// All that its steps go around, and the line from the last one back to the start.
    Within,
    /// Its steps, as a light line.
    Along,
}

/// What stands between two parts of a prompt. It reaches every side of its cell, whatever the size of that.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Separator {
    pub inked: Inked,
    pub start: At,
    pub steps: &'static [Step],
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Drawn {
    Arms(Arms),
    Rails(Vec<Rail>),
    /// So many dashes, as far from each other as from those of the next cell.
    Dashes {
        along: Along,
        weight: Weight,
        many: u8,
    },
    Diagonals(&'static [Diagonal]),
    /// Two arms with a round corner between them. Both are light.
    Round(Arms),
    Blocks(Vec<Part>),
    /// The whole cell, this much of it.
    Shade(f32),
    Separator(Separator),
}

/// The arms of `─` to `╋`, four characters for each: up, right, down and left, where 1 is light and 2 is heavy. A
/// dashed line has none.
const BOXES: [&str; 76] = [
    "0101", "0202", "1010", "2020", "", "", "", "", "", "", "", "", // ─━│┃ and dashes
    "0110", "0210", "0120", "0220", // ┌┍┎┏
    "0011", "0012", "0021", "0022", // ┐┑┒┓
    "1100", "1200", "2100", "2200", // └┕┖┗
    "1001", "1002", "2001", "2002", // ┘┙┚┛
    "1110", "1210", "2110", "1120", "2120", "2210", "1220",
    "2220", // ├┝┞┟┠┡┢┣
    "1011", "1012", "2011", "1021", "2021", "2012", "1022",
    "2022", // ┤┥┦┧┨┩┪┫
    "0111", "0112", "0211", "0212", "0121", "0122", "0221",
    "0222", // ┬┭┮┯┰┱┲┳
    "1101", "1102", "1201", "1202", "2101", "2102", "2201",
    "2202", // ┴┵┶┷┸┹┺┻
    "1111", "1112", "1211", "1212", "2111", "1121", "2121",
    "2112", // ┼┽┾┿╀╁╂╃
    "2211", "1122", "1221", "2212", "1222", "2122", "2221",
    "2222", // ╄╅╆╇╈╉╊╋
];

/// The arms of `╴` to `╿`, in the same way.
const HALVES: [&str; 12] = [
    "0001", "1000", "0100", "0010", "0002", "2000", "0200", "0020", "0201", "1020", "0102", "2010",
];

/// The arms of `═` to `╬`, in the same way, where 3 is double.
const DOUBLES: [&str; 29] = [
    "0303", "3030", // ═║
    "0310", "0130", "0330", "0013", "0031", "0033", // ╒╓╔╕╖╗
    "1300", "3100", "3300", "1003", "3001", "3003", // ╘╙╚╛╜╝
    "1310", "3130", "3330", "1013", "3031", "3033", // ╞╟╠╡╢╣
    "0313", "0131", "0333", "1303", "3101", "3303", // ╤╥╦╧╨╩
    "1313", "3131", "3333", // ╪╫╬
];

/// The quarters of `▖` to `▟`: the upper left one, the upper right one, the lower left one and the lower right one.
const QUARTERS: [&str; 10] = [
    "0010", "0001", "1000", "1011", "1001", "1110", "1101", "0100", "0110", "0111",
];

/// How `character` is drawn, or none when the font writes it.
pub(super) fn drawn(character: char) -> Option<Drawn> {
    let code = u32::from(character);
    let from = |first: u32| (code - first) as usize;
    let eighths = |left, top, right, bottom| {
        Some(Drawn::Blocks(vec![Part {
            left,
            top,
            right,
            bottom,
        }]))
    };
    match code {
        0x2504..=0x250b | 0x254c..=0x254f => Some(Drawn::Dashes {
            along: if code & 2 == 0 {
                Along::Row
            } else {
                Along::Column
            },
            weight: if code & 1 == 0 {
                Weight::Light
            } else {
                Weight::Heavy
            },
            many: match code {
                0x2504..=0x2507 => 3,
                0x2508..=0x250b => 4,
                _ => 2,
            },
        }),
        0x2500..=0x254b => arms(BOXES[from(0x2500)]).map(Drawn::Arms),
        0x2550..=0x256c => Some(Drawn::Rails(rails(DOUBLES[from(0x2550)]))),
        0x2571 => Some(Drawn::Diagonals(&[Diagonal::Rising])),
        0x2572 => Some(Drawn::Diagonals(&[Diagonal::Falling])),
        0x2573 => Some(Drawn::Diagonals(&[Diagonal::Rising, Diagonal::Falling])),
        0x256d => arms("0110").map(Drawn::Round),
        0x256e => arms("0011").map(Drawn::Round),
        0x256f => arms("1001").map(Drawn::Round),
        0x2570 => arms("1100").map(Drawn::Round),
        0x2574..=0x257f => arms(HALVES[from(0x2574)]).map(Drawn::Arms),
        0x2580 => eighths(0, 0, 8, 4),
        0x2581..=0x2588 => eighths(0, 8 - (code - 0x2580) as u8, 8, 8),
        0x2589..=0x258f => eighths(0, 0, (0x2590 - code) as u8, 8),
        0x2590 => eighths(4, 0, 8, 8),
        0x2591 => Some(Drawn::Shade(0.25)),
        0x2592 => Some(Drawn::Shade(0.5)),
        0x2593 => Some(Drawn::Shade(0.75)),
        0x2594 => eighths(0, 0, 8, 1),
        0x2595 => eighths(7, 0, 8, 8),
        0x2596..=0x259f => Some(Drawn::Blocks(quarters(QUARTERS[from(0x2596)]))),
        _ => separator(character).map(Drawn::Separator),
    }
}

const TOP_LEFT: At = (0., 0.);
const TOP_RIGHT: At = (1., 0.);
const BOTTOM_LEFT: At = (0., 1.);
const BOTTOM_RIGHT: At = (1., 1.);

/// How far the handle of a bend is from its end for a quarter of a circle, as a part of the radius.
const ROUND: f32 = 0.552_284_8;

const TO_THE_RIGHT: &[Step] = &[Step::Line((1., 0.5)), Step::Line(BOTTOM_LEFT)];
const TO_THE_LEFT: &[Step] = &[Step::Line((0., 0.5)), Step::Line(BOTTOM_RIGHT)];
const ROUND_TO_THE_RIGHT: &[Step] = &[
    Step::Bend {
        by: [(ROUND, 0.), (1., 0.5 - ROUND / 2.)],
        to: (1., 0.5),
    },
    Step::Bend {
        by: [(1., 0.5 + ROUND / 2.), (ROUND, 1.)],
        to: BOTTOM_LEFT,
    },
];
const ROUND_TO_THE_LEFT: &[Step] = &[
    Step::Bend {
        by: [(1. - ROUND, 0.), (0., 0.5 - ROUND / 2.)],
        to: (0., 0.5),
    },
    Step::Bend {
        by: [(0., 0.5 + ROUND / 2.), (1. - ROUND, 1.)],
        to: BOTTOM_RIGHT,
    },
];

/// The separator that a Nerd Font has at `character`, where its set of them comes from Powerline.
fn separator(character: char) -> Option<Separator> {
    use Inked::{Along, Within};
    let (inked, start, steps): (_, _, &'static [Step]) = match character {
        '\u{e0b0}' => (Within, TOP_LEFT, TO_THE_RIGHT),
        '\u{e0b1}' => (Along, TOP_LEFT, TO_THE_RIGHT),
        '\u{e0b2}' => (Within, TOP_RIGHT, TO_THE_LEFT),
        '\u{e0b3}' => (Along, TOP_RIGHT, TO_THE_LEFT),
        '\u{e0b4}' => (Within, TOP_LEFT, ROUND_TO_THE_RIGHT),
        '\u{e0b5}' => (Along, TOP_LEFT, ROUND_TO_THE_RIGHT),
        '\u{e0b6}' => (Within, TOP_RIGHT, ROUND_TO_THE_LEFT),
        '\u{e0b7}' => (Along, TOP_RIGHT, ROUND_TO_THE_LEFT),
        '\u{e0b8}' => (
            Within,
            TOP_LEFT,
            &[Step::Line(BOTTOM_RIGHT), Step::Line(BOTTOM_LEFT)],
        ),
        '\u{e0b9}' | '\u{e0bf}' => (Along, TOP_LEFT, &[Step::Line(BOTTOM_RIGHT)]),
        '\u{e0ba}' => (
            Within,
            TOP_RIGHT,
            &[Step::Line(BOTTOM_RIGHT), Step::Line(BOTTOM_LEFT)],
        ),
        '\u{e0bb}' | '\u{e0bd}' => (Along, TOP_RIGHT, &[Step::Line(BOTTOM_LEFT)]),
        '\u{e0bc}' => (
            Within,
            TOP_LEFT,
            &[Step::Line(TOP_RIGHT), Step::Line(BOTTOM_LEFT)],
        ),
        '\u{e0be}' => (
            Within,
            TOP_LEFT,
            &[Step::Line(TOP_RIGHT), Step::Line(BOTTOM_RIGHT)],
        ),
        // All of the cell but the arrow to the left, and all of it but the one to the right.
        '\u{e0d6}' => (
            Within,
            TOP_RIGHT,
            &[
                Step::Line((0., 0.5)),
                Step::Line(BOTTOM_RIGHT),
                Step::Line(BOTTOM_LEFT),
                Step::Line(TOP_LEFT),
            ],
        ),
        '\u{e0d7}' => (
            Within,
            TOP_LEFT,
            &[
                Step::Line((1., 0.5)),
                Step::Line(BOTTOM_LEFT),
                Step::Line(BOTTOM_RIGHT),
                Step::Line(TOP_RIGHT),
            ],
        ),
        _ => return None,
    };
    Some(Separator {
        inked,
        start,
        steps,
    })
}

fn arms(written: &str) -> Option<Arms> {
    let mut weights = written.bytes().map(|weight| match weight {
        b'1' => Some(Weight::Light),
        b'2' => Some(Weight::Heavy),
        _ => None,
    });
    Some(Arms {
        up: weights.next()?,
        right: weights.next()?,
        down: weights.next()?,
        left: weights.next()?,
    })
}

/// The lines of a character with these arms, each cut off where another one is in its way, so that a double corner is open
/// between its two lines.
fn rails(written: &str) -> Vec<Rail> {
    const DOUBLE: u8 = b'3';
    const NONE: u8 = b'0';
    let sides = [Side::Up, Side::Right, Side::Down, Side::Left];
    let arms = written.as_bytes();
    let mut rails = Vec::new();
    for (at, to) in sides.into_iter().enumerate() {
        let runs_through = arms[(at + 2) % 4] != NONE;
        // The arms that cross this one: the one at the top or the left of it, and the one across from that.
        let (first, second) = match to {
            Side::Up | Side::Down => (arms[3], arms[1]),
            Side::Left | Side::Right => (arms[0], arms[2]),
        };
        let mut rail = |across, from| rails.push(Rail { to, across, from });
        // A line of a double arm turns into the line next to it, or goes around the corner outside of the other one.
        let double = |near: u8, far: u8| match (near, far) {
            (DOUBLE, _) => 2,
            (_, DOUBLE) if !runs_through => 0,
            _ => 1,
        };
        match arms[at] {
            NONE => {}
            DOUBLE => {
                rail(0, double(first, second));
                rail(2, double(second, first));
            }
            _ if runs_through => rail(1, 1),
            _ => rail(
                1,
                match (first, second) {
                    (DOUBLE, DOUBLE) => 2,
                    (DOUBLE, _) | (_, DOUBLE) => 0,
                    _ => 1,
                },
            ),
        }
    }
    rails
}

fn quarters(written: &str) -> Vec<Part> {
    let places = [(0, 0), (4, 0), (0, 4), (4, 4)];
    let filled = written.bytes().zip(places).filter(|(it, _)| *it == b'1');
    filled
        .map(|(_, (left, top))| Part {
            left,
            top,
            right: left + 4,
            bottom: top + 4,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(character: char) -> String {
        let Some(Drawn::Arms(Arms {
            up,
            right,
            down,
            left,
        })) = drawn(character)
        else {
            panic!("{character} is made of lines");
        };
        [up, right, down, left]
            .map(|weight| match weight {
                None => '0',
                Some(Weight::Light) => '1',
                Some(Weight::Heavy) => '2',
            })
            .iter()
            .collect()
    }

    #[test]
    fn a_line_has_the_arms_of_its_name() {
        // The last of each group, so that one too many or too few before it is seen.
        for (character, arms) in [
            ('│', "1010"),
            ('┌', "0110"),
            ('┏', "0220"),
            ('┓', "0022"),
            ('┗', "2200"),
            ('┛', "2002"),
            ('├', "1110"),
            ('┣', "2220"),
            ('┫', "2022"),
            ('┳', "0222"),
            ('┻', "2202"),
            ('┼', "1111"),
            ('╋', "2222"),
            ('╴', "0001"),
            ('╿', "2010"),
        ] {
            assert_eq!(written(character), arms, "{character}");
        }
    }

    /// The square in the middle of the cell of `character`, with one more line at each side of it.
    fn raster(character: char) -> [String; 5] {
        let Some(Drawn::Rails(rails)) = drawn(character) else {
            panic!("{character} has a double line");
        };
        let mut raster = [[b'.'; 5]; 5];
        for Rail { to, across, from } in rails {
            let (across, from) = (usize::from(across) + 1, usize::from(from));
            let run = match to {
                Side::Right | Side::Down => from + 1..5,
                Side::Left | Side::Up => 0..4 - from,
            };
            for along in run {
                match to {
                    Side::Right | Side::Left => raster[across][along] = b'#',
                    Side::Up | Side::Down => raster[along][across] = b'#',
                }
            }
        }
        raster.map(|row| String::from_utf8_lossy(&row).into_owned())
    }

    #[test]
    fn double_lines_meet_and_are_open_between_them() {
        for (character, rows) in [
            ('═', [".....", "#####", ".....", "#####", "....."]),
            ('║', [".#.#.", ".#.#.", ".#.#.", ".#.#.", ".#.#."]),
            ('╔', [".....", ".####", ".#...", ".#.##", ".#.#."]),
            ('╝', [".#.#.", "##.#.", "...#.", "####.", "....."]),
            ('╣', [".#.#.", "##.#.", "...#.", "##.#.", ".#.#."]),
            ('╩', [".#.#.", "##.##", ".....", "#####", "....."]),
            ('╬', [".#.#.", "##.##", ".....", "##.##", ".#.#."]),
        ] {
            assert_eq!(raster(character), rows, "{character}");
        }
    }

    #[test]
    fn a_light_line_meets_a_double_one() {
        for (character, rows) in [
            ('╒', [".....", "..###", "..#..", "..###", "..#.."]),
            ('╖', [".....", ".....", "####.", ".#.#.", ".#.#."]),
            ('╟', [".#.#.", ".#.#.", ".#.##", ".#.#.", ".#.#."]),
            ('╡', ["..#..", "###..", "..#..", "###..", "..#.."]),
            ('╤', [".....", "#####", ".....", "#####", "..#.."]),
            ('╥', [".....", ".....", "#####", ".#.#.", ".#.#."]),
            ('╪', ["..#..", "#####", "..#..", "#####", "..#.."]),
            ('╫', [".#.#.", ".#.#.", "#####", ".#.#.", ".#.#."]),
        ] {
            assert_eq!(raster(character), rows, "{character}");
        }
    }

    #[test]
    fn a_dashed_line_has_the_dashes_of_its_name() {
        let dashes = |along, weight, many| {
            Some(Drawn::Dashes {
                along,
                weight,
                many,
            })
        };
        assert_eq!(drawn('┄'), dashes(Along::Row, Weight::Light, 3));
        assert_eq!(drawn('┇'), dashes(Along::Column, Weight::Heavy, 3));
        assert_eq!(drawn('┉'), dashes(Along::Row, Weight::Heavy, 4));
        assert_eq!(drawn('┊'), dashes(Along::Column, Weight::Light, 4));
        assert_eq!(drawn('╌'), dashes(Along::Row, Weight::Light, 2));
        assert_eq!(drawn('╏'), dashes(Along::Column, Weight::Heavy, 2));
    }

    #[test]
    fn a_block_fills_its_part_of_the_cell() {
        let blocks = |character| match drawn(character) {
            Some(Drawn::Blocks(parts)) => parts
                .iter()
                .map(|it| (it.left, it.top, it.right, it.bottom))
                .collect::<Vec<_>>(),
            other => panic!("{character} is {other:?}"),
        };
        assert_eq!(blocks('▁'), [(0, 7, 8, 8)]);
        assert_eq!(blocks('█'), [(0, 0, 8, 8)]);
        assert_eq!(blocks('▉'), [(0, 0, 7, 8)]);
        assert_eq!(blocks('▏'), [(0, 0, 1, 8)]);
        assert_eq!(blocks('▚'), [(0, 0, 4, 4), (4, 4, 8, 8)]);
        assert_eq!(blocks('▟'), [(4, 0, 8, 4), (0, 4, 4, 8), (4, 4, 8, 8)]);
    }

    fn separator_of(character: char) -> Separator {
        match drawn(character) {
            Some(Drawn::Separator(separator)) => separator,
            other => panic!("{character:?} is {other:?}"),
        }
    }

    /// The edge of a separator, its bends as many short lines.
    fn edge(separator: Separator) -> Vec<At> {
        let mut edge = vec![separator.start];
        for step in separator.steps {
            let from = edge[edge.len() - 1];
            match *step {
                Step::Line(to) => edge.push(to),
                Step::Bend {
                    by: [out, into],
                    to,
                } => edge.extend((1..=32).map(|at| {
                    let t = at as f32 / 32.;
                    let on = |a: f32, b: f32, c: f32, d: f32| {
                        let u = 1. - t;
                        a * u * u * u + 3. * b * u * u * t + 3. * c * u * t * t + d * t * t * t
                    };
                    (
                        on(from.0, out.0, into.0, to.0),
                        on(from.1, out.1, into.1, to.1),
                    )
                })),
            }
        }
        edge
    }

    /// What is filled of the cell of `character`, looked at in five places of eight rows.
    fn filled(character: char) -> [String; 8] {
        let separator = separator_of(character);
        assert_eq!(separator.inked, Inked::Within, "{character:?}");
        let edge = edge(separator);
        let is_within = |(x, y): At| {
            let sides = edge.iter().zip(edge.iter().cycle().skip(1));
            let crossed = sides.filter(|(from, to)| {
                (from.1 > y) != (to.1 > y)
                    && x < from.0 + (y - from.1) / (to.1 - from.1) * (to.0 - from.0)
            });
            crossed.count() % 2 == 1
        };
        std::array::from_fn(|row| {
            let places = (0..5)
                .map(|column| is_within(((column as f32 + 0.5) / 5., (row as f32 + 0.5) / 8.)));
            places.map(|it| if it { '#' } else { '.' }).collect()
        })
    }

    #[test]
    fn a_separator_of_a_prompt_reaches_every_side_of_its_cell() {
        for character in ('\u{e0b0}'..='\u{e0bf}').chain(['\u{e0d6}', '\u{e0d7}']) {
            let edge = edge(separator_of(character));
            let least = edge
                .iter()
                .fold((1_f32, 1_f32), |a, b| (a.0.min(b.0), a.1.min(b.1)));
            let most = edge
                .iter()
                .fold((0_f32, 0_f32), |a, b| (a.0.max(b.0), a.1.max(b.1)));
            assert_eq!((least, most), (TOP_LEFT, BOTTOM_RIGHT), "{character:?}");
        }
    }

    #[test]
    fn a_separator_fills_the_side_that_it_is_named_after() {
        let [arrow, arrow_back, round, round_back] =
            ['\u{e0b0}', '\u{e0b2}', '\u{e0b4}', '\u{e0b6}'];
        let to_the_right = [
            "#....", "##...", "###..", "####.", "####.", "###..", "##...", "#....",
        ];
        assert_eq!(filled(arrow), to_the_right);
        let back = |rows: [String; 8]| rows.map(|row| row.chars().rev().collect::<String>());
        assert_eq!(back(filled(arrow_back)), to_the_right);
        let bulge = [
            "##...", "####.", "#####", "#####", "#####", "#####", "####.", "##...",
        ];
        assert_eq!(filled(round), bulge);
        assert_eq!(back(filled(round_back)), bulge);

        // Two rows of each: how much of the first and the last one, and at which side.
        for (character, first, last) in [
            ('\u{e0b8}', ".....", "#####"),
            ('\u{e0ba}', ".....", "#####"),
            ('\u{e0bc}', "#####", "....."),
            ('\u{e0be}', "#####", "....."),
        ] {
            let rows = filled(character);
            assert_eq!(
                (rows[0].as_str(), rows[7].as_str()),
                (first, last),
                "{character:?}"
            );
        }
        assert!(filled('\u{e0b8}')[4].starts_with('#'), "the lower left");
        assert!(filled('\u{e0ba}')[4].ends_with('#'), "the lower right");
        assert!(filled('\u{e0bc}')[4].starts_with('#'), "the upper left");
        assert!(filled('\u{e0be}')[4].ends_with('#'), "the upper right");
    }

    #[test]
    fn what_is_left_of_an_arrow_is_all_the_rest_of_its_cell() {
        for (arrow, rest) in [('\u{e0b2}', '\u{e0d6}'), ('\u{e0b0}', '\u{e0d7}')] {
            for (arrow, rest) in filled(arrow).iter().zip(filled(rest)) {
                let other = |it| if it == '#' { '.' } else { '#' };
                assert_eq!(arrow.chars().map(other).collect::<String>(), rest);
            }
        }
    }

    #[test]
    fn the_font_writes_the_rest() {
        for character in ['a', '⎯', '■', '●', ' ', '\u{e0a0}', '\u{e0c0}', '\u{f115}'] {
            assert_eq!(drawn(character), None, "{character}");
        }
    }
}
