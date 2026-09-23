use serde::{Deserialize, Serialize};

/// Named emoji for agent identity.
/// Values are emoji names, not characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Emoji {
    Hammer,
    Wrench,
    Gear,
    Magnifier,
    Shield,
    Rocket,
    Brain,
    Lightbulb,
    Star,
    Sparkles,
    Fire,
    Bolt,
    Eye,
    Pencil,
    Book,
    Clipboard,
    Bug,
    Broom,
    Seedling,
    Robot,
}

impl Emoji {
    pub fn as_char(&self) -> &str {
        match self {
            Self::Hammer => "\u{1f528}",
            Self::Wrench => "\u{1f527}",
            Self::Gear => "\u{2699}\u{fe0f}",
            Self::Magnifier => "\u{1f50d}",
            Self::Shield => "\u{1f6e1}\u{fe0f}",
            Self::Rocket => "\u{1f680}",
            Self::Brain => "\u{1f9e0}",
            Self::Lightbulb => "\u{1f4a1}",
            Self::Star => "\u{2b50}",
            Self::Sparkles => "\u{2728}",
            Self::Fire => "\u{1f525}",
            Self::Bolt => "\u{26a1}",
            Self::Eye => "\u{1f441}\u{fe0f}",
            Self::Pencil => "\u{270f}\u{fe0f}",
            Self::Book => "\u{1f4d6}",
            Self::Clipboard => "\u{1f4cb}",
            Self::Bug => "\u{1f41b}",
            Self::Broom => "\u{1f9f9}",
            Self::Seedling => "\u{1f331}",
            Self::Robot => "\u{1f916}",
        }
    }
}

impl std::fmt::Display for Emoji {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_char())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_shows_character() {
        assert_eq!(Emoji::Hammer.to_string(), "\u{1f528}");
        assert_eq!(Emoji::Sparkles.to_string(), "\u{2728}");
    }

    #[test]
    fn as_char() {
        assert_eq!(Emoji::Rocket.as_char(), "\u{1f680}");
    }
}
