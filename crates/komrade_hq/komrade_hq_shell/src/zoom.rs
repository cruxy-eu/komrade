//! How large the text of a tab is drawn: its code, or its terminal.

/// How large the text of a tab is drawn, as a percentage of the size of the mockup: one of [`Zoom::STEPS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Zoom(u16);

/// Why a percentage is no zoom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{percent}% is not one of the sizes of the text")]
pub struct ZoomError {
    pub percent: u16,
}

impl Zoom {
    /// The sizes that zooming in and out goes through, as a browser's do.
    pub const STEPS: [u16; 9] = [70, 80, 90, 100, 110, 125, 150, 175, 200];

    /// The size of the mockup.
    pub const ACTUAL: Self = Self(100);

    pub fn percent(self) -> u16 {
        self.0
    }

    /// How many times the size of the mockup this is.
    pub fn factor(self) -> f32 {
        f32::from(self.0) / 100.
    }

    /// The next size up, or this one when it is the largest.
    pub fn larger(self) -> Self {
        let next = Self::STEPS.iter().find(|step| **step > self.0);
        Self(next.copied().unwrap_or(self.0))
    }

    /// The next size up, and after the largest the smallest.
    pub fn next_round(self) -> Self {
        match self.larger() {
            larger if larger == self => Self(Self::STEPS[0]),
            larger => larger,
        }
    }

    /// The next size down, or this one when it is the smallest.
    pub fn smaller(self) -> Self {
        let next = Self::STEPS.iter().rev().find(|step| **step < self.0);
        Self(next.copied().unwrap_or(self.0))
    }
}

impl Default for Zoom {
    fn default() -> Self {
        Self::ACTUAL
    }
}

impl TryFrom<u16> for Zoom {
    type Error = ZoomError;

    fn try_from(percent: u16) -> Result<Self, Self::Error> {
        if Self::STEPS.contains(&percent) {
            Ok(Self(percent))
        } else {
            Err(ZoomError { percent })
        }
    }
}
