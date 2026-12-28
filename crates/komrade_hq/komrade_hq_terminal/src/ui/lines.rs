//! The characters that are drawn and not written: the lines of a box, and blocks.
//!
//! A font makes them as high as its own line, and a row here is higher: a box would have gaps between its rows.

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
        _ => None,
    }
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

    #[test]
    fn the_font_writes_the_rest() {
        for character in ['a', '⎯', '■', '●', ' '] {
            assert_eq!(drawn(character), None, "{character}");
        }
    }
}
