//! One row of a terminal, shaped and ready to paint.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    App, Bounds, ContentMask, Hsla, PathBuilder, Pixels, Point, ShapedLine, SharedString,
    TextAlign, TextRun, UnderlineStyle, Window, fill, point, px, size,
};

use super::drawn as colour;
use super::lines::{
    self, Along, Arms, At, Diagonal, Drawn, Inked, Part, Rail, Separator, Side, Step, Weight,
};
use super::metrics::Metrics;
use crate::colour::Rgb;
use crate::symbols::{self, Fitted, Ink};
use crate::view::{Cell, Row, Style, Underline, UnderlineShape, Width};

/// A row, with what is painted of it.
pub(super) struct PaintedRow {
    /// What it was made of: another row, or another size, is another one.
    of: Arc<Row>,
    metrics: Metrics,
    /// Behind the cells that have another colour there than the screen.
    behind: Vec<(Range<usize>, Hsla)>,
    texts: Vec<Text>,
    lines: Vec<(usize, Drawn, Hsla)>,
    under: Vec<(Range<usize>, Underline)>,
    struck: Vec<(Range<usize>, Hsla)>,
}

/// Text that starts at a column.
struct Text {
    column: usize,
    /// How far it is from there, to stand on the line of the others and in the middle of its cells.
    off: Point<Pixels>,
    line: ShapedLine,
}

impl Text {
    /// One that is wider than its `room` runs on into the next cell, as it does in other terminals.
    fn in_the_middle_of(mut self, room: Pixels) -> Self {
        self.off.x = ((room - self.line.width()) / 2.).max(px(0.));
        self
    }
}

impl PaintedRow {
    pub fn of(row: &Arc<Row>, behind: Rgb, metrics: &Metrics, window: &Window) -> Self {
        let cells = &row.cells;
        let runs = |looks: &dyn Fn(&Cell) -> Option<Hsla>| runs(cells, looks);
        Self {
            behind: runs(&|cell| (cell.background != behind).then(|| colour(cell.background))),
            struck: runs(&|cell| cell.style.struck.then(|| colour(cell.foreground))),
            under: self::runs(cells, &|cell| cell.style.underline),
            texts: texts(cells, metrics, window),
            lines: cells
                .iter()
                .enumerate()
                .filter_map(|(column, cell)| {
                    let drawn = lines::drawn(cell.character)?;
                    Some((column, drawn, colour(cell.foreground)))
                })
                .collect(),
            of: Arc::clone(row),
            metrics: metrics.clone(),
        }
    }

    /// Whether this is `row`, at that size.
    pub fn is_of(&self, row: &Arc<Row>, metrics: &Metrics) -> bool {
        Arc::ptr_eq(&self.of, row) && self.metrics == *metrics
    }

    pub fn paint_behind(&self, origin: Point<Pixels>, window: &mut Window) {
        let metrics = &self.metrics;
        for (columns, colour) in &self.behind {
            window.paint_quad(fill(across(origin, columns, metrics), *colour));
        }
    }

    pub fn paint(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let metrics = &self.metrics;
        for (columns, underline) in &self.under {
            paint_under(origin, columns, *underline, metrics, window);
        }
        for (column, drawn, colour) in &self.lines {
            paint_drawn(origin, *column, drawn, *colour, metrics, window);
        }
        for Text { column, off, line } in &self.texts {
            let at = origin + point(metrics.x(*column), px(0.)) + *off;
            // A character that cannot be painted leaves its cell empty, and the next frame tries again.
            let _ = line.paint(at, metrics.row, TextAlign::Left, None, window, cx);
        }
        for (columns, colour) in &self.struck {
            let thick = metrics.snapped(px(metrics.factor)).max(px(1.));
            let y = origin.y + metrics.baseline - metrics.text * 0.3;
            let across = across(origin, columns, metrics);
            let line = Bounds::new(point(across.left(), y), size(across.size.width, thick));
            window.paint_quad(fill(line, *colour));
        }
    }
}

/// The room of `columns` in a row that starts at `origin`.
fn across(origin: Point<Pixels>, columns: &Range<usize>, metrics: &Metrics) -> Bounds<Pixels> {
    Bounds::new(
        origin + point(metrics.x(columns.start), px(0.)),
        size(metrics.x(columns.len()), metrics.row),
    )
}

/// The cells next to each other for which `looks` says the same.
fn runs<T: PartialEq>(
    cells: &[Cell],
    looks: &dyn Fn(&Cell) -> Option<T>,
) -> Vec<(Range<usize>, T)> {
    let mut runs: Vec<(Range<usize>, T)> = Vec::new();
    for (column, cell) in cells.iter().enumerate() {
        let Some(look) = looks(cell) else {
            continue;
        };
        match runs.last_mut() {
            Some((columns, last)) if columns.end == column && *last == look => {
                columns.end += 1;
            }
            _ => runs.push((column..column + 1, look)),
        }
    }
    runs
}

/// The text of `cells`. The characters that every font of code has at one width go together, and any other one goes alone:
/// it may come from another font, and the ones after it stay in their columns.
fn texts(cells: &[Cell], metrics: &Metrics, window: &Window) -> Vec<Text> {
    let mut texts = Vec::new();
    let mut together = Together::default();
    for (column, cell) in cells.iter().enumerate() {
        let is_plain = cell.character == ' ' || cell.character.is_ascii_graphic();
        if is_plain && cell.marks.is_empty() && cell.width == Width::Narrow {
            together.push(column, cell, metrics);
            continue;
        }
        texts.extend(std::mem::take(&mut together).shaped(metrics.text, metrics, window));
        if cell.width == Width::RestOfWide || lines::drawn(cell.character).is_some() {
            continue;
        }
        let room = metrics.x(if cell.width == Width::Wide { 2 } else { 1 });
        let alone = |size| {
            let mut alone = Together::default();
            alone.push(column, cell, metrics);
            alone.shaped(size, metrics, window)
        };
        if symbols::is_one(cell.character) {
            texts.extend(symbol(cell.character, room, metrics, window, alone));
            continue;
        }
        texts.extend(alone(metrics.text).map(|text| text.in_the_middle_of(room)));
    }
    texts.extend(together.shaped(metrics.text, metrics, window));
    texts
}

/// The symbol `character` in its `room`, and no wider than that. `alone` shapes it as text of a size.
fn symbol(
    character: char,
    room: Pixels,
    metrics: &Metrics,
    window: &Window,
    alone: impl Fn(Pixels) -> Option<Text>,
) -> Option<Text> {
    let text = alone(metrics.text)?;
    // Most Nerd Fonts say that a symbol is as wide as a letter, and draw it wider.
    let fitted = text.line.runs.first().and_then(|run| {
        let system = window.text_system();
        let drawn = system.typographic_bounds(run.font_id, metrics.text, character);
        let drawn = drawn.ok()?;
        let ink = Ink {
            left: drawn.left().into(),
            right: drawn.right().into(),
            middle: drawn.center().y.into(),
        };
        symbols::fitted(ink, room.into())
    });
    match fitted {
        Some(Fitted { size, right, up }) => {
            let mut text = alone(metrics.text * size)?;
            text.off += point(px(right), px(-up));
            Some(text)
        }
        None => Some(text.in_the_middle_of(room)),
    }
}

/// Characters that are shaped as one.
#[derive(Default)]
struct Together {
    column: usize,
    text: String,
    runs: Vec<TextRun>,
    /// The style and the colour of the last run.
    last: Option<(bool, bool, Rgb)>,
}

impl Together {
    fn push(&mut self, column: usize, cell: &Cell, metrics: &Metrics) {
        if self.text.is_empty() {
            if cell.character == ' ' {
                return;
            }
            self.column = column;
        }
        let before = self.text.len();
        self.text.push(cell.character);
        self.text.extend(&cell.marks);
        let len = self.text.len() - before;
        let Style { bold, italic, .. } = cell.style;
        let looks = Some((bold, italic, cell.foreground));
        match self.runs.last_mut() {
            Some(run) if self.last == looks => run.len += len,
            _ => {
                let font = metrics.font_of(cell.character);
                let font = if bold { font.bold() } else { font };
                self.runs.push(TextRun {
                    len,
                    font: if italic { font.italic() } else { font },
                    color: colour(cell.foreground),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                });
                self.last = looks;
            }
        }
    }

    /// As text of `size`, on the line of the others.
    fn shaped(self, size: Pixels, metrics: &Metrics, window: &Window) -> Option<Text> {
        if self.text.is_empty() {
            return None;
        }
        let text = SharedString::from(self.text);
        let line = window
            .text_system()
            .shape_line(text, size, &self.runs, None);
        // gpui puts a line in the middle of its row by its own font, which may be another one than that of its neighbours.
        let its_baseline = (metrics.row + line.ascent - line.descent) / 2.;
        Some(Text {
            column: self.column,
            off: point(px(0.), metrics.baseline - its_baseline),
            line,
        })
    }
}

fn paint_under(
    origin: Point<Pixels>,
    columns: &Range<usize>,
    Underline { shape, colour }: Underline,
    metrics: &Metrics,
    window: &mut Window,
) {
    let colour = super::drawn(colour);
    let across = across(origin, columns, metrics);
    let thick = metrics.snapped(px(metrics.factor)).max(px(1.));
    let y = origin.y + metrics.baseline + px(2. * metrics.factor);
    let mut line = |y: Pixels, wavy: bool| {
        let style = UnderlineStyle {
            thickness: thick,
            color: Some(colour),
            wavy,
        };
        window.paint_underline(point(across.left(), y), across.size.width, &style);
    };
    let (dash, gap) = match shape {
        UnderlineShape::Single => return line(y, false),
        UnderlineShape::Curly => return line(y, true),
        UnderlineShape::Double => {
            line(y, false);
            return line(y + thick * 2., false);
        }
        UnderlineShape::Dotted => (thick, thick),
        // As many in each cell, so that they meet from one to the next.
        UnderlineShape::Dashed => (metrics.column * 0.6, metrics.column * 0.4),
    };
    let mut x = across.left();
    while x < across.right() {
        let end = (x + dash).min(across.right());
        window.paint_quad(fill(
            Bounds::from_corners(point(x, y), point(end, y + thick)),
            colour,
        ));
        x += dash + gap;
    }
}

/// Paints `drawn` in the cell of `column`, in a row that starts at `origin`.
fn paint_drawn(
    origin: Point<Pixels>,
    column: usize,
    drawn: &Drawn,
    colour: Hsla,
    metrics: &Metrics,
    window: &mut Window,
) {
    let cell = Bounds::new(
        origin + point(metrics.x(column), px(0.)),
        size(metrics.column, metrics.row),
    );
    match drawn {
        Drawn::Shade(much) => window.paint_quad(fill(cell, colour.opacity(*much))),
        Drawn::Blocks(parts) => {
            for part in parts {
                window.paint_quad(fill(part_of(cell, *part), colour));
            }
        }
        Drawn::Arms(arms) => paint_arms(cell, *arms, colour, metrics, window),
        Drawn::Rails(rails) => paint_rails(cell, rails, colour, metrics, window),
        Drawn::Dashes {
            along,
            weight,
            many,
        } => paint_dashes(cell, *along, *weight, *many, colour, metrics, window),
        Drawn::Diagonals(diagonals) => {
            for diagonal in *diagonals {
                let (from, to) = match diagonal {
                    Diagonal::Rising => (cell.bottom_left(), cell.top_right()),
                    Diagonal::Falling => (cell.origin, cell.bottom_right()),
                };
                let mut path = PathBuilder::stroke(thickness(Weight::Light, metrics));
                path.move_to(from);
                path.line_to(to);
                if let Ok(path) = path.build() {
                    window.paint_path(path, colour);
                }
            }
        }
        Drawn::Round(arms) => paint_round(cell, *arms, colour, metrics, window),
        Drawn::Separator(separator) => {
            let cell = metrics.cell_on_pixels(origin, column);
            paint_separator(cell, *separator, colour, metrics, window)
        }
    }
}

/// The `cell` is [on whole pixels](Metrics::cell_on_pixels), as the colour behind the cells next to it is: a side in the
/// middle of a pixel would be a seam between the two.
fn paint_separator(
    cell: Bounds<Pixels>,
    separator: Separator,
    colour: Hsla,
    metrics: &Metrics,
    window: &mut Window,
) {
    let at = |(x, y): At| cell.origin + point(cell.size.width * x, cell.size.height * y);
    let mut path = match separator.inked {
        Inked::Within => PathBuilder::fill(),
        Inked::Along => PathBuilder::stroke(thickness(Weight::Light, metrics)),
    };
    path.move_to(at(separator.start));
    for step in separator.steps {
        match *step {
            Step::Line(to) => path.line_to(at(to)),
            Step::Bend {
                by: [out, into],
                to,
            } => path.cubic_bezier_to(at(to), at(out), at(into)),
        }
    }
    if let Ok(path) = path.build() {
        // Half of a line along the edge of the cell is outside of it, and is cut off.
        window.with_content_mask(Some(ContentMask { bounds: cell }), |window| {
            window.paint_path(path, colour);
        });
    }
}

fn part_of(cell: Bounds<Pixels>, part: Part) -> Bounds<Pixels> {
    let at = |x: u8, y: u8| {
        let eighths = |of: Pixels, many: u8| of * (f32::from(many) / 8.);
        cell.origin + point(eighths(cell.size.width, x), eighths(cell.size.height, y))
    };
    Bounds::from_corners(at(part.left, part.top), at(part.right, part.bottom))
}

/// How thick a line of a box is, in whole pixels.
fn thickness(weight: Weight, metrics: &Metrics) -> Pixels {
    let light = metrics.snapped(px(metrics.factor)).max(px(1.));
    match weight {
        Weight::Light => light,
        Weight::Heavy => light * 2.,
    }
}

/// Where a line of `thick` through the middle of `from` to `to` starts, across it.
fn middle(from: Pixels, to: Pixels, thick: Pixels, metrics: &Metrics) -> Pixels {
    metrics.snapped((from + to - thick) / 2.)
}

fn paint_arms(
    cell: Bounds<Pixels>,
    arms: Arms,
    colour: Hsla,
    metrics: &Metrics,
    window: &mut Window,
) {
    let of = |weight: Option<Weight>| weight.map_or(px(0.), |it| thickness(it, metrics));
    let (up, right, down, left) = (of(arms.up), of(arms.right), of(arms.down), of(arms.left));
    // An arm runs on through the lines that cross it, so that a corner is filled.
    let (tall, wide) = (left.max(right), up.max(down));
    let top_of = |thick| middle(cell.top(), cell.bottom(), thick, metrics);
    let left_of = |thick| middle(cell.left(), cell.right(), thick, metrics);
    let mut arm = |thick: Pixels, from: Point<Pixels>, to: Point<Pixels>| {
        if thick > px(0.) {
            window.paint_quad(fill(Bounds::from_corners(from, to), colour));
        }
    };
    let (upper, lower) = (top_of(tall), top_of(tall) + tall);
    let (first, last) = (left_of(wide), left_of(wide) + wide);
    let (x, y) = (left_of(up), top_of(right));
    arm(up, point(x, cell.top()), point(x + up, lower));
    arm(right, point(first, y), point(cell.right(), y + right));
    let (x, y) = (left_of(down), top_of(left));
    arm(down, point(x, upper), point(x + down, cell.bottom()));
    arm(left, point(cell.left(), y), point(last, y + left));
}

fn paint_rails(
    cell: Bounds<Pixels>,
    rails: &[Rail],
    colour: Hsla,
    metrics: &Metrics,
    window: &mut Window,
) {
    let thick = thickness(Weight::Light, metrics);
    let square = point(
        middle(cell.left(), cell.right(), thick * 3., metrics),
        middle(cell.top(), cell.bottom(), thick * 3., metrics),
    );
    for Rail { to, across, from } in rails {
        let start = thick * f32::from(*from);
        let end = thick * 3. - start;
        let at = square + point(thick, thick) * f32::from(*across);
        let (from, to) = match to {
            Side::Up => (point(at.x, cell.top()), point(at.x + thick, square.y + end)),
            Side::Down => (
                point(at.x, square.y + start),
                point(at.x + thick, cell.bottom()),
            ),
            Side::Left => (
                point(cell.left(), at.y),
                point(square.x + end, at.y + thick),
            ),
            Side::Right => (
                point(square.x + start, at.y),
                point(cell.right(), at.y + thick),
            ),
        };
        window.paint_quad(fill(Bounds::from_corners(from, to), colour));
    }
}

/// Half of a gap is at each end of the cell, so the dashes go on evenly in the next one.
fn paint_dashes(
    cell: Bounds<Pixels>,
    along: Along,
    weight: Weight,
    many: u8,
    colour: Hsla,
    metrics: &Metrics,
    window: &mut Window,
) {
    let thick = thickness(weight, metrics);
    let (start, length) = match along {
        Along::Row => (cell.left(), cell.size.width),
        Along::Column => (cell.top(), cell.size.height),
    };
    let each = length / f32::from(many);
    let gap = each * 0.4;
    for dash in 0..many {
        let from = start + each * f32::from(dash) + gap / 2.;
        let (from, to) = (metrics.snapped(from), metrics.snapped(from + each - gap));
        let (from, to) = match along {
            Along::Row => {
                let y = middle(cell.top(), cell.bottom(), thick, metrics);
                (point(from, y), point(to, y + thick))
            }
            Along::Column => {
                let x = middle(cell.left(), cell.right(), thick, metrics);
                (point(x, from), point(x + thick, to))
            }
        };
        window.paint_quad(fill(Bounds::from_corners(from, to), colour));
    }
}

fn paint_round(
    cell: Bounds<Pixels>,
    arms: Arms,
    colour: Hsla,
    metrics: &Metrics,
    window: &mut Window,
) {
    let thick = thickness(Weight::Light, metrics);
    let centre = point(
        middle(cell.left(), cell.right(), thick, metrics) + thick / 2.,
        middle(cell.top(), cell.bottom(), thick, metrics) + thick / 2.,
    );
    let radius = cell.size.width / 2.;
    let (end_y, start_y) = match arms.up {
        Some(_) => (cell.top(), centre.y - radius),
        None => (cell.bottom(), centre.y + radius),
    };
    let end_x = match arms.left {
        Some(_) => cell.left(),
        None => cell.right(),
    };
    let mut path = PathBuilder::stroke(thick);
    path.move_to(point(centre.x, end_y));
    path.line_to(point(centre.x, start_y));
    path.curve_to(point(end_x, centre.y), centre);
    if let Ok(path) = path.build() {
        window.paint_path(path, colour);
    }
}
