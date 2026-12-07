//! The colour a PTY session is shown in.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A colour in one of the forms tmux reads: a name (`teal`, `brightred`,
/// `grey50`), `colour0` to `colour255` (or `color…`), or `#rrggbb`.
///
/// It lands in the user's tmux format strings, so nothing else is let in.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PtyColor(String);

/// A text that is not a colour tmux reads.
#[derive(Debug, thiserror::Error)]
#[error("not a colour such as teal, colour33 or #2aa198: {0:?}")]
pub struct PtyColorError(String);

impl PtyColor {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn is_color(text: &str) -> bool {
        if let Some(hex) = text.strip_prefix('#') {
            return hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit());
        }
        let indexed = text
            .strip_prefix("colour")
            .or_else(|| text.strip_prefix("color"));
        if let Some(index) = indexed.filter(|index| !index.is_empty()) {
            return index.chars().all(|c| c.is_ascii_digit()) && index.parse::<u8>().is_ok();
        }
        let digits = text.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        digits.len() < text.len() && digits.chars().all(|c| c.is_ascii_digit())
    }
}

impl TryFrom<String> for PtyColor {
    type Error = PtyColorError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if Self::is_color(&text) {
            Ok(Self(text))
        } else {
            Err(PtyColorError(text))
        }
    }
}

impl FromStr for PtyColor {
    type Err = PtyColorError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::try_from(text.to_string())
    }
}

impl From<PtyColor> for String {
    fn from(color: PtyColor) -> Self {
        color.0
    }
}

impl fmt::Display for PtyColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_forms_tmux_reads_are_colours() {
        for color in [
            "teal",
            "brightred",
            "grey50",
            "default",
            "colour0",
            "colour255",
            "color33",
            "#2aa198",
            "#2AA198",
        ] {
            assert_eq!(color.parse::<PtyColor>().unwrap().as_str(), color);
        }
    }

    #[test]
    fn anything_else_is_not_let_into_a_format_string() {
        for text in [
            "",
            "#",
            "#2aa19",
            "#2aa198ff",
            "#gggggg",
            "colour256",
            "colour-1",
            "50grey",
            "dark slate",
            "red,bold",
            "#{session_name}",
            "red]",
        ] {
            assert!(text.parse::<PtyColor>().is_err(), "{text:?} was let in");
        }
    }

    #[test]
    fn it_is_read_from_a_string() {
        let color: PtyColor = serde_json::from_str(r##""#2aa198""##).unwrap();
        assert_eq!(color.as_str(), "#2aa198");
        assert!(serde_json::from_str::<PtyColor>(r#""red,bold""#).is_err());
    }
}
