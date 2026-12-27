//! How wide the list and the files at the side are: they give way before the main area does.

/// How wide the main area stays while a side can still give way: room for the title of a change next to its number.
const MAIN: f32 = 480.;

/// How narrow the list and the files get, and no narrower: a name and what stands beside it are still read there.
const LIST_AT_LEAST: f32 = 240.;
const FILES_AT_LEAST: f32 = 180.;

/// How wide each side is drawn. One that is hidden has no width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sides {
    pub(crate) list: f32,
    pub(crate) files: f32,
}

impl Sides {
    /// The sides of a window that is `window` wide, when the list would be `list` wide and the files `files`.
    /// The files give way first, and then the list.
    pub(crate) fn of(window: f32, list: f32, files: f32) -> Self {
        let over = (list + files + MAIN - window).max(0.);
        let from_files = over.min((files - FILES_AT_LEAST).max(0.));
        let from_list = (over - from_files).min((list - LIST_AT_LEAST).max(0.));
        Self {
            list: list - from_list,
            files: files - from_files,
        }
    }

    /// How much of a window that is `window` wide is left between them.
    pub(crate) fn between(self, window: f32) -> f32 {
        (window - self.list - self.files).max(0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: f32 = 330.;
    const FILES: f32 = 276.;

    #[test]
    fn a_wide_window_has_both_sides_as_wide_as_they_are() {
        let sides = Sides::of(1440., LIST, FILES);

        assert_eq!((sides.list, sides.files), (LIST, FILES));
        assert_eq!(sides.between(1440.), 1440. - LIST - FILES);
    }

    #[test]
    fn the_files_give_way_first_and_then_the_list_and_neither_goes_under_its_least() {
        let files_alone = Sides::of(1050., LIST, FILES);
        assert_eq!((files_alone.list, files_alone.files), (LIST, 240.));
        assert_eq!(files_alone.between(1050.), MAIN);

        let both = Sides::of(800., LIST, FILES);
        assert_eq!((both.list, both.files), (LIST_AT_LEAST, FILES_AT_LEAST));
    }

    #[test]
    fn a_hidden_side_stays_hidden_and_leaves_its_room() {
        let sides = Sides::of(720., LIST, 0.);

        assert_eq!((sides.list, sides.files), (LIST_AT_LEAST, 0.));
        assert_eq!(sides.between(720.), MAIN);
    }
}
