//! How large a terminal is, and whose size counts.

/// How many columns and rows of cells a terminal has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    columns: u16,
    rows: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "a terminal has 2 to {max} columns and 1 to {max} rows: `{columns}` by `{rows}`",
    max = Size::MAX
)]
pub struct SizeError {
    pub columns: u16,
    pub rows: u16,
}

impl Size {
    /// The most columns, and the most rows.
    pub const MAX: u16 = 1000;

    /// What a terminal has until the window said how much room there is.
    pub(crate) const UNTIL_TOLD: Self = Self {
        columns: 80,
        rows: 24,
    };

    /// A wide character takes two columns, so a terminal has at least those.
    pub fn new(columns: u16, rows: u16) -> Result<Self, SizeError> {
        if (2..=Self::MAX).contains(&columns) && (1..=Self::MAX).contains(&rows) {
            Ok(Self { columns, rows })
        } else {
            Err(SizeError { columns, rows })
        }
    }

    pub fn columns(self) -> u16 {
        self.columns
    }

    pub fn rows(self) -> u16 {
        self.rows
    }
}

/// Whether the size of this terminal counts for the size of the session, which other terminals may show too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeWeight {
    /// The session gets this size: it is shown, in the window that I am in.
    Decides,
    /// The other terminals of the session decide: I am elsewhere.
    GivesWay,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_has_room_for_a_wide_character_and_an_end() {
        assert_eq!(Size::new(2, 1).map(|size| size.columns()), Ok(2));
        assert_eq!(
            Size::new(1, 1),
            Err(SizeError {
                columns: 1,
                rows: 1
            })
        );
        assert!(Size::new(80, 0).is_err());
        assert!(Size::new(80, Size::MAX + 1).is_err());
        assert_eq!(
            Size::new(1, 7).unwrap_err().to_string(),
            "a terminal has 2 to 1000 columns and 1 to 1000 rows: `1` by `7`"
        );
    }
}
