//! The symbols of a Nerd Font, which prompts and file lists are full of: most fonts of code have none of them, and the
//! system has no font for them either, so each would be a box.

/// Whether `character` is one that Nerd Fonts give a symbol: those that Unicode leaves to whoever makes a font, and
/// the signs of power. The heart and the lightning that they have too are in the fonts of every system.
pub(crate) fn is_one(character: char) -> bool {
    matches!(
        character,
        '\u{e000}'..='\u{f8ff}'
            | '\u{f0000}'..='\u{ffffd}'
            | '\u{100000}'..='\u{10fffd}'
            | '\u{23fb}'..='\u{23fe}'
            | '\u{2b58}'
    )
}

/// The family among those that are `installed` which draws the symbols, or none when no Nerd Font is there.
///
/// One that has nothing but symbols comes first, then one whose symbols are as wide as a letter.
pub(crate) fn family_among(installed: &[String]) -> Option<&str> {
    let rank = |family: &str| {
        let (of, kind) = family.split_once("Nerd Font")?;
        Some(match (of.trim(), kind.trim()) {
            ("Symbols", "Mono") => 0,
            ("Symbols", _) => 1,
            (_, "Mono") => 2,
            (_, "") => 3,
            _ => 4,
        })
    };
    let ranked = installed
        .iter()
        .filter_map(|family| Some((rank(family)?, family.as_str())));
    ranked.min().map(|(_, family)| family)
}

/// How far a symbol reaches out of its cells on purpose, as a part of those: the flames of a prompt do so to leave no gap
/// to their neighbours.
const OVERLAP: f32 = 0.1;

/// What a font draws of a symbol, from where its text starts: to the right, and up from the line that it stands on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ink {
    pub left: f32,
    pub right: f32,
    pub middle: f32,
}

/// How a symbol is drawn that is too wide for its cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fitted {
    /// Its size, as a part of that of the text.
    pub size: f32,
    /// How far it goes to the right, to start with its first cell.
    pub right: f32,
    /// How far it goes up, to have its middle where it was.
    pub up: f32,
}

/// How a symbol is drawn to stay in its `room`, or none when it fits as it is.
pub(crate) fn fitted(ink: Ink, room: f32) -> Option<Fitted> {
    let wide = ink.right - ink.left;
    (wide > room * (1. + OVERLAP)).then(|| {
        let size = room / wide;
        Fitted {
            size,
            right: -ink.left * size,
            up: ink.middle * (1. - size),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn among(installed: &[&str]) -> Option<String> {
        let installed: Vec<String> = installed.iter().map(|it| (*it).to_owned()).collect();
        family_among(&installed).map(str::to_owned)
    }

    #[test]
    fn the_symbols_come_from_a_font_of_symbols_and_then_from_a_narrow_one() {
        let mut installed = vec![
            "Hack Nerd Font",
            "Hack Nerd Font Mono",
            "Hack Nerd Font Propo",
            "Menlo",
            "Symbols Nerd Font",
            "Symbols Nerd Font Mono",
        ];
        for expected in [
            "Symbols Nerd Font Mono",
            "Symbols Nerd Font",
            "Hack Nerd Font Mono",
            "Hack Nerd Font",
            "Hack Nerd Font Propo",
        ] {
            assert_eq!(among(&installed).as_deref(), Some(expected));
            installed.retain(|family| *family != expected);
        }
        assert_eq!(among(&installed), None);
    }

    #[test]
    fn of_two_that_are_as_good_it_is_always_the_same_one() {
        let (one, other) = ("Hack Nerd Font Mono", "Noto Nerd Font Mono");
        assert_eq!(among(&[one, other]), among(&[other, one]));
    }

    #[test]
    fn a_symbol_is_one_and_what_i_read_is_none() {
        // The arrow of a prompt, a folder, one of the many newer ones, and the sign of power.
        for symbol in ['\u{e0b0}', '\u{f115}', '\u{f0219}', '\u{23fb}'] {
            assert!(is_one(symbol), "{symbol:?}");
        }
        for other in ['a', 'é', 'ж', '語', '→', '✻', '❯', '─', '⚡', ' '] {
            assert!(!is_one(other), "{other:?}");
        }
    }

    #[test]
    fn a_symbol_that_is_too_wide_is_drawn_as_wide_as_its_room_and_stays_where_it_was() {
        let ink = |left, right| Ink {
            left,
            right,
            middle: 6.,
        };
        let fits = Fitted {
            size: 0.5,
            right: -1.,
            up: 3.,
        };
        assert_eq!(fitted(ink(2., 18.), 8.), Some(fits));
        assert_eq!(fitted(ink(1., 5.), 8.), None);
        let arrow = ink(-0.5, 8.);
        assert_eq!(fitted(arrow, 8.), None, "it goes a little further");
    }
}
