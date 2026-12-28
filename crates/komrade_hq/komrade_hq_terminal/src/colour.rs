//! The colours of a terminal.

/// A colour, by how much it has of each part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Rgb {
    /// The colour that is written as `0xrrggbb`.
    pub const fn hex(colour: u32) -> Self {
        Self {
            red: (colour >> 16) as u8,
            green: (colour >> 8) as u8,
            blue: colour as u8,
        }
    }

    /// Two thirds of it, for faint text.
    pub(crate) fn dimmed(self) -> Self {
        let dim = |part: u8| (u16::from(part) * 2 / 3) as u8;
        Self {
            red: dim(self.red),
            green: dim(self.green),
            blue: dim(self.blue),
        }
    }
}

/// The colours that a program means when it names one by its number, or none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    /// Black, red, green, yellow, blue, magenta, cyan and white, and then the bright one of each.
    pub ansi: [Rgb; 16],
}

/// The colours of the main screen, with others in its tone for what it does not draw.
impl Default for Palette {
    fn default() -> Self {
        Self {
            foreground: Rgb::hex(0xb4b5bb),
            background: Rgb::hex(0x0e0e10),
            cursor: Rgb::hex(0xe6e6e9),
            ansi: [
                0x2c2d33, 0xeb5757, 0x4cb782, 0xf2c94c, 0x6e79d6, 0xa26ef0, 0x56b6c2, 0xb4b5bb,
                0x7d7f87, 0xff7b7b, 0x6fd3a0, 0xffdb70, 0x929bea, 0xc099f5, 0x7fd1dc, 0xe6e6e9,
            ]
            .map(Rgb::hex),
        }
    }
}

impl Palette {
    /// The colour with the number `index`: the sixteen named ones, a cube of 6 by 6 by 6, and 24 greys.
    pub(crate) fn numbered(&self, index: u8) -> Rgb {
        const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];
        match index {
            0..=15 => self.ansi[usize::from(index)],
            16..=231 => {
                let at = usize::from(index - 16);
                Rgb {
                    red: CUBE[at / 36],
                    green: CUBE[at / 6 % 6],
                    blue: CUBE[at % 6],
                }
            }
            232..=255 => {
                let grey = 8 + (index - 232) * 10;
                Rgb {
                    red: grey,
                    green: grey,
                    blue: grey,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_numbered_colour_is_a_named_one_one_of_the_cube_or_a_grey() {
        let palette = Palette::default();

        assert_eq!(palette.numbered(1), palette.ansi[1]);
        assert_eq!(palette.numbered(16), Rgb::hex(0x000000));
        assert_eq!(palette.numbered(208), Rgb::hex(0xff8700));
        assert_eq!(palette.numbered(231), Rgb::hex(0xffffff));
        assert_eq!(palette.numbered(232), Rgb::hex(0x080808));
        assert_eq!(palette.numbered(255), Rgb::hex(0xeeeeee));
    }
}
