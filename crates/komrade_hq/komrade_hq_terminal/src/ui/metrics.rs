//! How large a cell is, and which cell is where.

use gpui::{
    Bounds, Font, FontFallbacks, FontFeatures, Pixels, Point, SharedString, Window, font, point,
    px, size,
};
use komrade_hq_shell::Zoom;

use crate::mouse::{Half, Pointed};
use crate::size::Size;
use crate::symbols;
use crate::view::Place;

/// The size of the text, and how high a row is, in the mockup.
const TEXT: f32 = 13.;
const ROW: f32 = 20.;

/// The size of a cell and of the text in it, at one zoom.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Metrics {
    pub family: SharedString,
    /// Where the symbols are from that `family` lacks.
    pub symbols: Option<SharedString>,
    pub factor: f32,
    pub text: Pixels,
    pub column: Pixels,
    pub row: Pixels,
    /// How far the line that the text stands on is below the top of its row.
    pub baseline: Pixels,
    /// A point of the screen has this many pixels.
    pub scale: f32,
}

impl Metrics {
    /// Those of `family` at `zoom`, or none when the font has no width.
    pub fn of(
        family: &SharedString,
        symbols: Option<&SharedString>,
        zoom: Zoom,
        window: &Window,
    ) -> Option<Self> {
        let factor = zoom.factor();
        let (text, row) = (px(TEXT * factor), px(ROW * factor));
        let system = window.text_system();
        let id = system.resolve_font(&plain(family));
        let column = system.em_advance(id, text).ok()?;
        (column > px(0.)).then(|| Self {
            family: family.clone(),
            symbols: symbols.cloned(),
            factor,
            text,
            column,
            row,
            baseline: (row + system.ascent(id, text) - system.descent(id, text).abs()) / 2.,
            scale: window.scale_factor(),
        })
    }

    /// The font of `character`. Only a symbol is looked for in another one than the system would take.
    pub fn font_of(&self, character: char) -> Font {
        let symbols = self.symbols.as_ref();
        let symbols = symbols.filter(|_| symbols::is_one(character));
        Font {
            fallbacks: symbols.map(|it| FontFallbacks::from_fonts(vec![it.to_string()])),
            ..plain(&self.family)
        }
    }

    /// How many cells there is room for in `width` by `height`.
    pub fn cells_in(&self, width: Pixels, height: Pixels) -> Option<Size> {
        let cells = |room: Pixels, cell: Pixels| {
            // What is too much for a `u16` is its most, and is then the most that a terminal has.
            ((room / cell + ROUNDED).floor() as u16).min(Size::MAX)
        };
        Size::new(cells(width, self.column), cells(height, self.row)).ok()
    }

    /// The left end of `column`, from the first one.
    pub fn x(&self, column: usize) -> Pixels {
        self.column * column as f32
    }

    /// The top of `row`, from the first one.
    pub fn y(&self, row: usize) -> Pixels {
        self.row * row as f32
    }

    /// The room of `columns` cells from `place` on, in a grid that starts at `origin`.
    pub fn cells(&self, origin: Point<Pixels>, place: Place, columns: usize) -> Bounds<Pixels> {
        let at = origin + point(self.x(place.column), self.y(place.row));
        Bounds::new(at, size(self.x(columns), self.row))
    }

    /// The cell at `position` in a grid that starts at `origin`. Above and left of it is its first row and column.
    pub fn pointed(&self, origin: Point<Pixels>, position: Point<Pixels>) -> Pointed {
        let from = position - origin;
        let column = (from.x / self.column).max(0.);
        let half = match column.fract() < 0.5 && from.x >= px(0.) {
            true => Half::Left,
            false if from.x < px(0.) => Half::Left,
            false => Half::Right,
        };
        Pointed {
            place: Place {
                row: (from.y / self.row).max(0.) as usize,
                column: column as usize,
            },
            half,
        }
    }

    /// The cell of `column` in a row that starts at `origin`, with each side at a whole pixel: its right side is the left one
    /// of the next cell. A width that is rounded by itself would end a pixel before or after that.
    pub fn cell_on_pixels(&self, origin: Point<Pixels>, column: usize) -> Bounds<Pixels> {
        let from = origin + point(self.x(column), px(0.));
        let to = origin + point(self.x(column + 1), self.row);
        Bounds::from_corners(
            from.map(|it| self.on_a_pixel(it)),
            to.map(|it| self.on_a_pixel(it)),
        )
    }

    /// The pixel that gpui has a side at `position` of a coloured rectangle start with: half of one goes towards zero.
    fn on_a_pixel(&self, position: Pixels) -> Pixels {
        let pixels = f32::from(position) * self.scale;
        px((pixels.abs() - 0.5).ceil().copysign(pixels) / self.scale)
    }

    /// `length` as a whole number of pixels, so that a line is as sharp as the ones next to it.
    pub fn snapped(&self, length: Pixels) -> Pixels {
        px((f32::from(length) * self.scale).round() / self.scale)
    }
}

/// Room for a whole number of cells has them all, however it is rounded.
const ROUNDED: f32 = 0.001;

/// The font of a terminal. It draws no two characters as one: each has a cell, and the cursor is on one of them.
pub(super) fn plain(family: &SharedString) -> Font {
    Font {
        features: FontFeatures::disable_ligatures(),
        ..font(family.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> Metrics {
        Metrics {
            family: "Menlo".into(),
            symbols: Some("Hack Nerd Font Mono".into()),
            factor: 1.,
            text: px(13.),
            column: px(7.8),
            row: px(20.),
            baseline: px(14.),
            scale: 2.,
        }
    }

    #[test]
    fn a_symbol_falls_back_to_the_font_of_the_symbols_and_a_letter_does_not() {
        let fallbacks = |character| {
            let font = metrics().font_of(character);
            assert_eq!(font.family, "Menlo");
            font.fallbacks.map(|it| it.fallback_list().to_vec())
        };
        let symbols = vec!["Hack Nerd Font Mono".to_owned()];
        assert_eq!(fallbacks('\u{f115}'), Some(symbols));
        assert_eq!(fallbacks('a'), None);
        assert_eq!(fallbacks('語'), None);
    }

    #[test]
    fn a_cell_on_whole_pixels_ends_where_the_next_one_starts() {
        let origin = point(px(300.3), px(41.));
        for column in [px(7.8), px(7.05), px(11.74)] {
            let metrics = Metrics {
                column,
                ..metrics()
            };
            for at in 0..200 {
                let cell = metrics.cell_on_pixels(origin, at);
                let next = metrics.cell_on_pixels(origin, at + 1);
                assert_eq!(cell.right(), next.left(), "{at} of {column:?}");
                let sides = [cell.left(), cell.right(), cell.top(), cell.bottom()];
                assert!(sides.iter().all(|it| (f32::from(*it) * 2.).fract() == 0.));
                let moved = f32::from(cell.left() - (origin.x + metrics.x(at)));
                assert!(moved.abs() <= 0.251, "{at} of {column:?} moved by {moved}");
            }
        }
    }

    #[test]
    fn half_a_pixel_goes_towards_zero_as_it_does_behind_the_cells() {
        let on = |position| f32::from(metrics().on_a_pixel(px(position)));
        assert_eq!([on(0.), on(0.25), on(0.26), on(7.75)], [0., 0., 0.5, 7.5]);
    }

    #[test]
    fn a_part_of_a_cell_is_no_room_for_one() {
        let cells = |width, height| metrics().cells_in(px(width), px(height));
        assert_eq!(cells(780., 400.), Size::new(100, 20).ok());
        assert_eq!(cells(779., 399.), Size::new(99, 19).ok());
        assert_eq!(cells(1e9, 1e9), Size::new(Size::MAX, Size::MAX).ok());
        assert_eq!(cells(10., 400.), None);
        assert_eq!(cells(-5., 400.), None);
    }

    #[test]
    fn the_mouse_is_on_a_half_of_a_cell_and_never_before_the_first() {
        let pointed = |x, y| {
            let Pointed { place, half } =
                metrics().pointed(point(px(24.), px(20.)), point(px(x), px(y)));
            (place.row, place.column, half)
        };
        assert_eq!(pointed(24., 20.), (0, 0, Half::Left));
        assert_eq!(pointed(24. + 7.8 * 3. + 5., 61.), (2, 3, Half::Right));
        assert_eq!(pointed(3., 2.), (0, 0, Half::Left));
    }
}
